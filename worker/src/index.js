// One private R2 collection per deployment. A versioned journal coordinates trash and recovery.
const ROOT = "/dav/";
const PREFIX = "vault/";
const LIMIT = 16 * 1024 * 1024;
const PDF_LIMIT = 64 * 1024 * 1024;
const METHODS = "OPTIONS, PROPFIND, MKCOL, GET, HEAD, PUT, DELETE, POST";
const encoder = new TextEncoder();
const bytes = (s) => encoder.encode(s);
const xml = (s) => String(s).replace(/[&<>"']/g, c => ({
  "&":"&amp;", "<":"&lt;", ">":"&gt;", '"':"&quot;", "'":"&apos;"
})[c]);
const canonical = (s) => ROOT + s.split("/").map(encodeURIComponent).join("/");
const ext = (path) => /\.(md|svg|png|jpe?g|pdf|folio)$/i.test(path);
const valid = s => s && bytes(s).length <= 220 && !/^[.]|[. ]$|[\\/:*?"<>|\p{Cc}]/u.test(s);

function reply(status, body = null, headers = {}) {
  return new Response(body, {status, headers: {
    "Cache-Control": "private, no-store",
    "X-Content-Type-Options": "nosniff",
    "Content-Security-Policy": "default-src 'none'; sandbox",
    ...headers,
  }});
}
function fail(status, text, headers) { throw reply(status, text, headers); }

async function authorize(req, env) {
  const {DAV_USERNAME: user, DAV_PASSWORD: password} = env;
  if (!user || user.includes(":") || !password || password.length < 16 || !env.NOTES)
    fail(503, "Configure the bucket, username and a password of at least 16 characters.");
  const actual = (req.headers.get("authorization") || "").match(/^Basic ([A-Za-z0-9+/]+=*)$/i)?.[1] || "";
  const expected = btoa(String.fromCharCode(...bytes(user + ":" + password)));
  const digest = s => crypto.subtle.digest("SHA-256", bytes(s));
  const [a,b] = await Promise.all([digest(actual), digest(expected)]);
  if (!crypto.subtle.timingSafeEqual(a,b))
    fail(401,"Sign in to Folio",{"WWW-Authenticate":'Basic realm="Folio", charset="UTF-8"'});
}

function resource(url) {
  if (url.pathname === "/dav" || url.pathname === ROOT) return "";
  if (!url.pathname.startsWith(ROOT) || url.search) fail(404, "Use /dav/");
  let parts;
  try {
    parts = url.pathname.slice(ROOT.length).replace(/\/$/, "").split("/").map(decodeURIComponent);
  } catch { fail(400, "Invalid path encoding"); }
  if (!parts.every(valid) || parts.length > 17) fail(400,"Unsupported name or depth");
  const name = parts.join("/");
  if (bytes(PREFIX + name).length > 1000) fail(414,"Shorten the path");
  return name;
}
async function collection(bucket,name) {
  if (!name) return true;
  const result = await bucket.list({ prefix: bucket.prefix + name + "/", limit: 1 });
  return result.objects.length !== 0;
}
async function lookup(bucket,name) {
  if (!name) return {name, dir:true};
  const obj = await bucket.head(bucket.prefix + name);
  if (obj && ext(name)) return {name, obj};
  if (await collection(bucket,name)) return {name, dir:true};
  return null;
}
function properties({ name, dir, obj }) {
  const href = canonical(name) + (dir && name ? "/" : "");
  const label = name.split("/").pop() || "Folio";
  const props = dir ? "<D:resourcetype><D:collection/></D:resourcetype>" :
    "<D:resourcetype/><D:getcontenttype>application/octet-stream</D:getcontenttype>" +
    "<D:getcontentlength>" + obj.size + "</D:getcontentlength>" +
    "<D:getetag>" + xml(obj.httpEtag) + "</D:getetag>" +
    "<D:getlastmodified>" + obj.uploaded.toUTCString() + "</D:getlastmodified>";
  return "<D:response><D:href>" + xml(href) + "</D:href><D:propstat><D:prop>" +
    "<D:displayname>" + xml(label) + "</D:displayname>" + props +
    "</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>";
}
// The journal is outside the WebDAV namespace. The payload stays at its
// original R2 key while hidden. Only expired records can be garbage collected.
const JOURNAL = "folio-control/trash-v1.json";
const RETENTION = 30 * 86400 * 1000;
const BOOK_ID = /^(loop|example[0-9]+|[a-f0-9]+-[a-f0-9]+-[a-f0-9]+)$/;
const REV = /^[0-9a-f]{32}$/;

function identity(path) {
  const index = /^Notebooks\/[^/]+ · ([^/]+)\.md$/.exec(path);
  const dated = /^Notebooks\/[^/]+ - ([0-9]{8}-[0-9]{6}-[a-f0-9]{4})\.md$/.exec(path);
  const ink = /^Ink\/HTMD_([^/_]+)_(?=[0-9_]{1,40}\.)[0-9]+(?:_[0-9]+)*\.(png|svg)$/.exec(path);
  const pdf = /^FolioPDF\/([^/]+)\.(pdf|folio)$/.exec(path);
  const id = (index || dated || ink || pdf)?.[1];
  return id && BOOK_ID.test(id) ? "b:"+id : "f:"+path;
}
function validIdentity(key) {
  if (typeof key !== "string") return false;
  const s = key.slice(2);
  if (key.startsWith("b:")) return s.length<=96 && BOOK_ID.test(s);
  return key.startsWith("f:") && identity(s)===key && ext(s) &&
    s.split("/").length<=17 && s.split("/").every(valid) && bytes(PREFIX+s).length<=1000;
}
async function journal(bucket) {
  const obj = await bucket.get(bucket.journal);
  const entries = obj ? await obj.json() : [];
  // Older clients treated date-formatted indexes as independent files.
  // Prefer an existing notebook record if both keys are present.
  const records = new Map(entries.map(e=>[e.key,e]));
  for(const e of entries){
    if(!e.key.startsWith("f:"))continue;
    const key=identity(e.key.slice(2));
    if(key!==e.key){
      if(!records.has(key))records.set(key,{...e,key});
      records.delete(e.key);
    }
  }
  return {etag:obj?.httpEtag,records};
}
const expired = (e,now) => e.expired===true || (e.deleted>0 && now-e.deleted>=RETENTION);
const hidden = (records,name) => Boolean(records.get(identity(name))?.deleted);
const snapshot = (records, now) => Array.from(records.values(), e =>
    expired(e,now) ? {...e,title:"",expired:true} : e);

// Every change names its predecessor. Duplicate requests are safe after a
// dropped response. A stale restore cannot cancel a newer deletion.
async function exchange(bucket, changes, now=Date.now()) {
  if (!Array.isArray(changes) || changes.length>5000) fail(400,"Invalid change set");
  for (const change of changes) {
    if(!change || !validIdentity(change.key) || typeof change.rev!=="string" ||
       typeof change.base!=="string" || !REV.test(change.rev) ||
       (change.base!=="" && !REV.test(change.base)) || !Number.isSafeInteger(change.deleted) ||
       change.deleted<0 || typeof change.title!=="string" || change.title.length>512)
      fail(400,"Invalid Trash record");
  }
  for (let attempt=0;attempt<5;attempt++){
    const {records,etag} = await journal(bucket);
    let dirty=false;
    const stale=[];
    for(const {key,base,rev,deleted,title} of changes) {
      const old=records.get(key);
      if (old?.rev===rev) continue;
      if ((old?.rev??"")!==base || (old && expired(old,now)) ||
          (!deleted && !old?.deleted) || (deleted && old?.deleted)){
        stale.push(key); continue;
      }
      // Offline days count towards the 30 days. Future clock skew cannot extend it.
      records.set(key,{key,rev,deleted:deleted ? Math.min(deleted,now) : 0,title:deleted?title:""});
      dirty=true;
    }
    const entries=snapshot(records,now);
    if (dirty) {
      const json=JSON.stringify(entries);
      if (bytes(json).length > 8*1024*1024) fail(507,"Trash journal full");
      const onlyIf=new Headers(etag?{"If-Match":etag}:{"If-None-Match":"*"});
      const result=await bucket.put(bucket.journal,json,{onlyIf,httpMetadata:{contentType:"application/json"}});
      if (!result) continue;
    }
    return {version:1,now,entries,stale};
  }
  fail(409,"Trash changed during sync. Please retry.");
}
async function trashRequest(req,bucket){
  if (!["POST","GET"].includes(req.method)) return reply(405,null,{Allow:"GET, POST"});
  let changes=[];
  if(req.method==="POST"){
    if (Number(req.headers.get("Content-Length")||0)>8*1024*1024) fail(413,"Too many changes");
    const payload=await req.json().catch(()=>null);
    if(payload?.version!==1) fail(400,"Expected Folio Trash protocol v1");
    changes=payload.changes;
  }
  const result=await exchange(bucket,changes);
  return reply(200,JSON.stringify(result),{"Content-Type":"application/json"});
}
async function softDelete(req,bucket,name,records) {
  if (!name || !ext(name) || hidden(records,name)) return reply(404);
  const tag=req.headers.get("If-Match");
  if(!tag) return reply(428);
  const obj=await bucket.head(bucket.prefix+name);
  if(!obj) return reply(404);
  if(obj.httpEtag!==tag) return reply(412);
  const key=identity(name);
  const result=await exchange(bucket,[{key,base:records.get(key)?.rev||"",
    rev:crypto.randomUUID().replaceAll("-",""),deleted:Date.now(),title:name.slice(0,240)}]);
  return reply(result.stale.length?409:204);
}

// Expired markers survive permanently, so a client reconnecting after 30+ days
// cannot upload an old copy into the active collection. No live record is purged.
async function collect(bucket,now){
  const {records}=await journal(bucket);
  const gone=new Set(snapshot(records,now).filter(e=>e.expired).map(e=>e.key));
  if(!gone.size)return;
  let cursor;
  do{
    const page=await bucket.list({prefix:bucket.prefix,limit:1000,cursor});
    const keys=page.objects.filter(obj=>!obj.key.endsWith("/") &&
      gone.has(identity(obj.key.slice(bucket.prefix.length)))).map(obj=>obj.key);
    if(keys.length)await bucket.delete(keys);
    cursor=page.truncated?page.cursor:undefined;
  }while(cursor);
  const current=await journal(bucket);
  if(current.etag && Array.from(current.records.values()).some(e=>e.title&&expired(e,now))){
    await bucket.put(bucket.journal,JSON.stringify(snapshot(current.records,now)),{
      onlyIf:new Headers({"If-Match":current.etag}),httpMetadata:{contentType:"application/json"}
    });
  }
}
async function list(bucket,name,depth,records) {
  if (depth !== "0" && depth !== "1") fail(403, "Use Depth 0 or 1");
  const item = await lookup(bucket,name);
  if (!item) fail(404,"Collection or file missing");
  const responses = [properties(item)];
  if (item.dir && depth === "1") {
    const prefix = bucket.prefix + (name ? name + "/" : "");
    let cursor;
    const seen = new Set();
    const add = (key, obj) => {
      const leaf = key.slice(prefix.length).replace(/\/$/, "");
      if (obj && hidden(records,key.slice(bucket.prefix.length))) return;
      if (!valid(leaf) || (obj && !ext(leaf)) || seen.has(leaf)) return;
      seen.add(leaf);
      if (seen.size > 5000) fail(507,"Use a smaller collection");
      responses.push(properties({name:(name ? name+"/":"")+leaf, obj, dir: !obj}));
    };
    do {
      const page = await bucket.list({prefix, delimiter:"/", cursor, limit:1000});
      for (const dir of page.delimitedPrefixes) add(dir);
      for (const obj of page.objects) add(obj.key, obj);
      cursor = page.truncated ? page.cursor : undefined;
    } while (cursor);
  }
  return reply(207,'<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:">' +
    responses.join("") + "</D:multistatus>", {"Content-Type":"application/xml; charset=utf-8","DAV":"1","X-Folio-Trash":"1","X-Folio-PDF":"1"});
}
async function get(req,bucket,name) {
  const head = req.method === "HEAD";
  if (!name || !ext(name)) {
    if (head && await collection(bucket,name)) return reply(200);
    return reply(404);
  }
  const obj = head ? await bucket.head(bucket.prefix+name) : await bucket.get(bucket.prefix+name);
  if (!obj) return reply(404);
  const headers = {ETag:obj.httpEtag, "Last-Modified":obj.uploaded.toUTCString(),
    "Content-Length":String(obj.size), "Content-Type":"application/octet-stream",
    "Content-Disposition":"attachment"};
  if (req.headers.get("If-None-Match") === obj.httpEtag) return reply(304,null,{ETag:obj.httpEtag});
  return reply(200, head ? null : obj.body, headers);
}
async function write(req,bucket,name,isDir) {
  if (!name) fail(405, "Root already exists");
  if (isDir && name.split("/").length > 16) fail(409,"Folder nesting limit");
  if (!isDir && (!ext(name) || new URL(req.url).pathname.endsWith("/"))) fail(415,"Unsupported note format");
  const length = Number(req.headers.get("Content-Length") || 0);
  if (isDir && (length || (req.body && !(await req.body.getReader().read()).done))) fail(415, "Empty MKCOL only");
  const original=name.startsWith("FolioPDF/") && name.endsWith(".pdf") && identity(name).startsWith("b:");
  if (/\.folio$/i.test(name) && !(name.startsWith("FolioPDF/") && identity(name).startsWith("b:")))
    fail(415,"Not a Folio PDF companion");
  if (length > (original ? PDF_LIMIT : LIMIT)) fail(413,original?"64 MiB PDF limit":"16 MiB limit");
  if (!isDir && req.body && !req.headers.has("Content-Length")) fail(411,"Content-Length required");
  const parent = name.split("/").slice(0,-1).join("/");
  if (!(await collection(bucket,parent))) fail(409,"Create the parent first");
  const key = bucket.prefix + name;
  const before = await bucket.head(key);
  if(original&&before)return reply(412);
  const existsDir = await collection(bucket,name);
  if (isDir) {
    if (existsDir || before) return reply(405);
    const dir = await bucket.put(key+"/", "", { onlyIf:new Headers({"If-None-Match":"*"}) });
    return reply(dir ? 201 : 405);
  }
  if (existsDir) fail(409,"Path already holds a collection");
  const match = req.headers.get("If-Match");
  const fresh = req.headers.get("If-None-Match");
  if (match && fresh || fresh && fresh !== "*" || match && !/^"[^"]+"$/.test(match))
    fail(400,"Use one strong ETag or If-None-Match *");
  // Fast rejection and an atomic R2 precondition. A listing can become stale before a write.
  if ((match && match !== before?.httpEtag) || (fresh && before)) return reply(412);
  if (!match && !fresh && before) fail(428,"Supply If-Match to replace existing content");
  const onlyIf = new Headers(match ? {"If-Match": match} : {"If-None-Match":"*"});
  const obj = await bucket.put(key, req.body || new Uint8Array(0), {
    onlyIf, httpMetadata: {contentType:original?"application/pdf":"application/octet-stream"}
  });
  if (!obj) return reply(412);
  return reply(before ? 204 : 201,null,{ETag:obj.httpEtag});
}
// Switch the active namespace with one conditional R2 write. A request already
// in flight keeps its old namespace, even if it finishes after the switch.
const RESET = "folio-control/reset-v1.json";
const INITIAL = "0".repeat(32);
const generationID = x => typeof x === "string" && REV.test(x);
function space(store, generation) {
  if (!generationID(generation)) fail(503,"Invalid Folio generation");
  return {
    prefix: generation === INITIAL ? PREFIX : "folio-vaults/"+generation+"/",
    journal: generation === INITIAL ? JOURNAL : "folio-control/trash-"+generation+".json",
    head: k=>store.head(k), get: k=>store.get(k), list: opts=>store.list(opts),
    put: (k,body,opts)=>store.put(k,body,opts), delete: k=>store.delete(k),
  };
}
async function current(store) {
  const obj=await store.get(RESET);
  if(!obj)return {generation:INITIAL,etag:null,request:null,previous:null};
  const state=await obj.json();
  if(state?.version!==1 || !generationID(state.generation) || state.generation===INITIAL ||
     !generationID(state.request) || state.previous===state.generation ||
     (state.previous!==null && !generationID(state.previous)))fail(503,"Check Folio reset state");
  return {...state,etag:obj.httpEtag};
}
async function replace(store, prior, next) {
  const onlyIf=new Headers(prior.etag?{"If-Match":prior.etag}:{"If-None-Match":"*"});
  const obj=await store.put(RESET,JSON.stringify({version:1,generation:next.generation,
    previous:next.previous,request:next.request}),{onlyIf,httpMetadata:{contentType:"application/json"}});
  if(!obj)fail(409,"Vault changed. Check the current reset before retrying.");
  return {...next,etag:obj.httpEtag};
}
// Bounded batches, always from the start of the retired prefix. A timeout
// leaves the previous generation recorded for a retry or the scheduled job.
async function purge(store,state) {
  if(state.previous===null)return state;
  const retired=space(store,state.previous);
  await store.delete(retired.journal);
  for(let batch=0;batch<12;batch++) {
    const page=await store.list({prefix:retired.prefix,limit:1000});
    if(!page.objects.length) return replace(store,state,{...state,previous:null});
    await store.delete(page.objects.map(o=>o.key));
  }
  return state;
}
async function resetRequest(req,store,state) {
  if(req.headers.get("X-Folio-Reset")!=="1")fail(428,"Folio reset v1 required");
  if(req.method==="POST"){
    const length=Number(req.headers.get("Content-Length"));
    if(!(length>0 && length<=512) || req.headers.get("Content-Type")!=="application/json")
      fail(400,"Expected a small JSON confirmation");
    const body=await req.json().catch(()=>null);
    if(body?.version!==1 || body.confirm!=="ERASE SHARED VAULT" ||
       !generationID(body.request) || body.request===INITIAL) fail(400,"Explicit confirmation required");
    const match=req.headers.get("If-Match");
    if(!match)fail(428,"Missing vault generation");
    if(body.request!==state.request) {
      if(match!=='"'+state.generation+'"')fail(412,"Vault changed. Check the latest reset.");
      if(state.previous!==null)fail(409,"Previous cleanup still running");
      state=await replace(store,state,{generation:crypto.randomUUID().replaceAll("-",""),
        previous:state.generation,request:body.request});
    }
    state=await purge(store,state);
  } else if(req.method!=="GET")return reply(405,null,{Allow:"GET, POST"});
  return reply(state.previous===null?200:202,JSON.stringify({version:1,generation:state.generation,
    request:state.request,pending:state.previous!==null}),{"Content-Type":"application/json","X-Folio-Reset":"1"});
}
export default {
  async scheduled(event,env){
    const state=await purge(env.NOTES,await current(env.NOTES));
    await collect(space(env.NOTES,state.generation),event.scheduledTime);
  },
  async fetch(req,env) {
    try {
      const url = new URL(req.url);
      if (url.protocol !== "https:" && !["localhost","127.0.0.1","[::1]"].includes(url.hostname))
        return reply(403,"HTTPS required");
      await authorize(req,env);
      const state=await current(env.NOTES);
      if(url.pathname===ROOT+".folio-reset" && !url.search)return await resetRequest(req,env.NOTES,state);
      const rootProbe=req.method==="PROPFIND" && (url.pathname===ROOT||url.pathname==="/dav")
        && req.headers.get("X-Folio-Reset")==="1";
      const gen=state.generation;
      const supplied=req.headers.get("X-Folio-Generation");
      // Old clients can still use pre-reset data. Once reset, no old client
      // can write (even a new path), exchange tombstones or see the new vault.
      if(!rootProbe && (supplied||gen!==INITIAL) && supplied!==gen)
        return reply(409,"Vault reset. Open Folio 0.6.0 or later.");
      const bucket=space(env.NOTES,gen);
      const trash=url.pathname===ROOT+".folio-trash";
      const name=trash?"":resource(url);
      if(bytes(bucket.prefix+name).length>1023)return reply(414,"Shorten the path");
      if(name==="Archive/Folio" || name.startsWith("Archive/Folio/"))return reply(409,"Local recovery area");
      const handle=async()=>{
        if(trash)return trashRequest(req,bucket);
        const {records}=await journal(bucket);
        if(name && hidden(records,name))return reply(req.method==="PUT"?409:404);
        switch (req.method) {
          case "OPTIONS": return reply(204,null,{Allow:METHODS, DAV:"1"});
          case "PROPFIND": {
            const res=await list(bucket,name,req.headers.get("Depth")||"1",records);
            res.headers.set("X-Folio-Reset","1");
            res.headers.set("X-Folio-Generation",gen);
            return res;
          }
          case "DELETE": return softDelete(req,bucket,name,records);
          case "HEAD":
          case "GET": return get(req,bucket,name);
          case "MKCOL": return write(req,bucket,name,true);
          case "PUT": return write(req,bucket,name,false);
          default: return reply(405,null,{Allow:METHODS});
        }
      };
      const res=await handle();
      if(res.ok && ["PUT","MKCOL","DELETE","POST"].includes(req.method)
         && (await current(env.NOTES)).generation!==gen) {
        // Clean up a late write that outlived deletion of its old namespace.
        const key=trash||req.method==="DELETE" ? bucket.journal :
          bucket.prefix+name+(req.method==="MKCOL"?"/":"");
        await bucket.delete(key);
        return reply(409,"Vault reset during sync");
      }
      return res;
    } catch (error) {
      if (error instanceof Response) return error;
      return reply(503,"Storage unavailable. Check the R2 binding or retry later.");
    }
  }
};
