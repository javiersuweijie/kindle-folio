import assert from "node:assert/strict";
import {test, before, after} from "node:test";
import {Miniflare} from "miniflare";
import {spawn,execFile} from "node:child_process";
import {promisify} from "node:util";
import {mkdtemp,readFile,writeFile,mkdir,rm,readdir} from "node:fs/promises";
import path from "node:path";
import {tmpdir} from "node:os";

let mf,url,store;
const user="folio", password="local-fixture-password";
const auth="Basic "+Buffer.from(user+":"+password).toString("base64");
const bin=process.env.FOLIO_BIN;
before(async () => {
  mf=new Miniflare({unsafeTriggerHandlers:true,modules:true,scriptPath:"src/index.js",compatibilityDate:"2026-06-01",r2Buckets:["NOTES"],bindings:{DAV_USERNAME:user,DAV_PASSWORD:password},host:"127.0.0.1",port:0});
  url=new URL("/dav/",await mf.ready).href;
  store=await mf.getR2Bucket("NOTES");
});
after(async ()=>{await mf?.dispose()});
async function send(method,name="",body,headers={}) {
  return fetch(url+name,{method,body,headers:{Authorization:auth,...headers}});
}
async function status(code,p){
  const r=await p;
  assert.equal(r.status,code, r.status===code?undefined:await r.text());
  return r;
}
test("Basic sign-in, advertised methods and collection properties",async()=>{
  await status(401,fetch(url));
  assert.match((await status(204,send("OPTIONS"))).headers.get("Allow"),/PROPFIND/);
  const res=await status(207,send("PROPFIND","",undefined,{Depth:"0"}));
  assert.match(await res.text(),/<D:collection\/>/);
  await status(403,send("PROPFIND","",undefined,{Depth:"infinity"}));
});
test("R2 version checks, MKCOL, visible names, binary content and guarded deletion",async()=>{
  const folder=encodeURIComponent("Meeting & notes"), rel=folder+"/"+encodeURIComponent("One #1 — café.md");
  await status(409,send("PUT",rel,"pending"));
  await status(201,send("MKCOL",folder));
  await status(405,send("MKCOL",folder));
  const created=await status(201,send("PUT",rel,"first",{"If-None-Match":"*"}));
  const tag=created.headers.get("etag");
  assert.match(tag,/^".+"$/);
  const listing=await(await status(207,send("PROPFIND",folder+"/",undefined,{Depth:"1"}))).text();
  assert(listing.includes(rel));assert(listing.includes("Meeting &amp; notes"));
  assert.equal((await status(200,send("HEAD",rel))).headers.get("etag"),tag);
  await status(412,send("PUT",rel,"another",{"If-None-Match":"*"}));
  await status(428,send("PUT",rel,"another"));
  const results=await Promise.all(["second","third"].map(s=>send("PUT",rel,s,{"If-Match":tag})));
  assert.deepEqual(results.map(r=>r.status).sort(),[204,412]);
  await status(412,send("PUT",rel,"old",{"If-Match":tag}));
  await status(428,send("DELETE",rel));
  assert(["second","third"].includes(await(await send("GET",rel)).text()));
  await status(201,send("PUT","empty.md",""));
  const bytes=Buffer.from([255,2,50,0,37,200]);
  await status(201,send("PUT","drawing.png",bytes));
  assert.deepEqual(Buffer.from(await(await send("GET","drawing.png")).arrayBuffer()),bytes);
  await status(415,send("PUT","ignored.txt","data"));
  assert(await store.head("vault/drawing.png"));
});
test("real Folio clients exchange edits and preserve both sides of a conflict",{skip:!bin},async()=>{
  const temp=await mkdtemp(path.join(tmpdir(),"folio-r2-"));
  const run=async (id)=>promisify(execFile)(bin,["--worker","sync"],{env:{...process.env,FOLIO_ROOT:path.join(temp,id)},timeout:20000});
  try {
    for(const id of ["a","b"]){
      await mkdir(path.join(temp,id,"books"),{recursive:true});
      await mkdir(path.join(temp,id,"notes","日誌 & days"),{recursive:true});
      await writeFile(path.join(temp,id,"folio.json"),JSON.stringify({webdav:{url,username:user,password,enabled:true}}));
    }
    const filename=id=>path.join(temp,id,"notes","日誌 & days","A #1.md");
    await writeFile(filename("a"),"Scribe");await run("a");await run("b");
    assert.equal(await readFile(filename("b"),"utf8"),"Scribe");
    await writeFile(filename("b"),"Desktop");await run("b");await run("a");
    assert.equal(await readFile(filename("a"),"utf8"),"Desktop");
    await writeFile(filename("a"),"Hand");await writeFile(filename("b"),"Mac");
    await run("a");await run("b");
    assert.equal(await readFile(filename("b"),"utf8"),"Mac");
    const review=path.join(temp,"b","review"),[revision]=await readdir(review);
    assert.equal(await readFile(path.join(review,revision,"日誌 & days","A #1.md"),"utf8"),"Hand");
  }finally{await rm(temp,{recursive:true,force:true});}
});

// Exercise real Scribe touch targets, including the punctuation keys, through the live event loop.
test("touch-only setup, read-only test, save, automatic first sync, pause and forget", {skip:!bin,timeout:60000},async()=>{
  const root=await mkdtemp(path.join(tmpdir(),"folio-form-"));
  const config=path.join(root,"folio.json"),note="First sync.md";
  const vision={enabled:false,model:"unchanged"};
  await writeFile(config,JSON.stringify({vision}));
  await mkdir(path.join(root,"notes"));
  await writeFile(path.join(root,"notes",note),"From the setup screen");
  const app=spawn(bin,[],{env:{...process.env,FOLIO_ROOT:root},stdio:["pipe","pipe","pipe"]});
  let errors="",buffer="",state;
  app.stderr.on("data",d=>errors+=d);
  app.stdout.on("data",d=>{
    buffer+=d;
    if(buffer.includes("\n")){let row=buffer.slice(0,buffer.indexOf("\n"));buffer=buffer.slice(buffer.indexOf("\n")+1);state?.(JSON.parse(row));}
  });
  function touch(x,y) {
    const p=Math.round(x*2.5)+" "+Math.round(y*2.5);
    app.stdin.write("touch down "+p+"\ntouch up "+p+"\n");
  }
  function type(text) {
    for (const c of text) {
      const rows=["1234567890","qwertyuiop","asdfghjkl","zxcvbnm,.",":/.-_@+=!?","%&*#~$()[]"];
      const row=rows.findIndex(s=>s.includes(c));
      if(row<0)throw Error("No key for "+c);
      const x=372+(rows[row].indexOf(c)-(rows[row].length-1)/2)*72;
      touch(x,row<4?692+64*row:454+(row-4)*62);
    }
    touch(666,44);
  }
  async function readState(){
    return new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>reject(new Error("No response from Folio "+errors)),15000);
      state=s=>{clearTimeout(timer);resolve(s);};
      app.stdin.write("state\n");
    });
  }
  async function outcome(word){
    for(let i=0;i<80;i++){
      await readState();
      const msg=await readFile(path.join(root,"worker-v2.txt"),"utf8").catch(()=>"");
      if(msg.includes(word)){await readState();return;}
      await new Promise(r=>setTimeout(r,50));
    }
    throw Error("No result for "+word+" "+errors);
  }
  try {
    touch(38,37);touch(85,948);touch(90,209);touch(90,103);
    assert.equal((await readState()).menu,"connection");
    touch(100,284);type(url);
    touch(156,518);type("incorrect-password");
    touch(185,689);await outcome("Access denied");
    assert(!JSON.parse(await readFile(config)).webdav);
    // Dismiss any message before tapping the password row again.
    touch(155,516);type(password);
    touch(176,693);await outcome("Connected.");
    assert.equal(await store.head("vault/"+note),null);
    assert(!JSON.parse(await readFile(config)).webdav);
    touch(562,690);await outcome("Sent ");
    assert.equal(await (await store.get("vault/"+note)).text(),"From the setup screen");
    const settings=JSON.parse(await readFile(config));
    assert(settings.webdav.enabled);assert.equal(settings.webdav.url,url);
    assert.deepEqual(settings.vision,vision);
    touch(79,890);await readState();assert.equal(JSON.parse(await readFile(config)).webdav.enabled,false);
    touch(595,890);touch(595,890);await readState();assert.deepEqual(JSON.parse(await readFile(config)),{vision});
    assert(!errors.includes(password));assert(await store.head("vault/"+note));
  }finally{
    app.stdin.end("quit\n");await new Promise(r=>app.once("exit",r));await rm(root,{recursive:true,force:true});
  }
});

const tap=(x,y)=>{
  const point=Math.round(x*2.5)+" "+Math.round(y*2.5);
  return "touch down "+point+"\ntouch up "+point+"\n";
};
const library="key 15 0\n", select=tap(300,41), confirm=tap(245,944)+tap(445,590);
const restore=library+tap(85,948)+tap(90,262)+tap(65,103)+confirm;
const vault=library+tap(85,948)+tap(90,156);
const findNote=name=>vault+tap(330,103)+"paste "+Buffer.from(name).toString("hex")+"\nkey 28 0\n";
async function withDevices(check) {
  const temp=await mkdtemp(path.join(tmpdir(),"folio-trash-"));
  function device(id) {
    const root=path.join(temp,id), env={...process.env,FOLIO_ROOT:root};
    return {
      root, file:p=>path.join(root,"notes",p),
      sync:()=>promisify(execFile)(bin,["--worker","sync"],{env,timeout:20000}),
      index:async ()=>JSON.parse(await readFile(path.join(root,"trash-v1.json"),"utf8")),
      use:script=>new Promise((resolve,reject)=>{
        const p=spawn(bin,[],{env,timeout:20000});
        let data="",errors="";
        p.on("error",reject);
        p.stdout.on("data",d=>data+=d);p.stderr.on("data",d=>errors+=d);
        p.on("close",code=>{
          try {assert.equal(code,0,errors);resolve(JSON.parse(data.trim()));}
          catch(err){reject(err);}
        });
        p.stdin.end(script+"state\n");
      })
    };
  }
  try {
    const devices=["a","b","c"].map(device);
    for(const {root} of devices) {
      await mkdir(path.join(root,"notes"),{recursive:true});
      await mkdir(path.join(root,"books"));
      await writeFile(path.join(root,"folio.json"),JSON.stringify({webdav:{url,username:user,password,enabled:true}}));
    }
    await check(...devices);
  }finally{await rm(temp,{recursive:true,force:true});}
}

test("Folio offline edits survive deletion and a third empty device can restore from R2",{skip:!bin},()=>withDevices(async (a,b,c)=>{
  const file="00 remove me.md", href=encodeURIComponent(file);
  await writeFile(a.file(file),"original");await a.sync();await b.sync();
  await writeFile(b.file(file),"changed while offline");
  const state=await a.use(findNote(file)+select+tap(61,156)+confirm);
  assert.equal(state.pending,1,JSON.stringify(state));
  await assert.rejects(readFile(a.file(file)),{code:"ENOENT"});
  await a.sync();await b.sync();
  assert.equal((await a.index()).outbox.length,0);
  await assert.rejects(readFile(b.file(file)),{code:"ENOENT"});
  const [folder]=await readdir(b.file("Recovered"));
  assert.equal(await readFile(b.file("Recovered/"+folder+"/"+file),"utf8"),"changed while offline");
  await status(404,send("GET",href));await status(404,send("HEAD",href));
  await status(409,send("PUT",href,"stale",{"If-None-Match":"*"}));
  assert.equal(await (await store.get("vault/"+file)).text(),"original");
  await c.sync();
  await assert.rejects(readFile(c.file(file)),{code:"ENOENT"});
  assert.equal((await c.use(restore)).pending,1);
  await c.sync();await a.sync();await b.sync();
  for (const device of [a,b,c]) assert.equal(await readFile(device.file(file),"utf8"),"original");
}));

test("Editable notebooks, previews and Markdown sync, archive and restore together",{skip:!bin},()=>withDevices(async (a,b)=>{
  await a.use("key 49 1\npaste 456e67696e656572696e67\nkey 28 0\npen down 400 500 0.6\npen move 410 520 0.4\npen up 460 530 0.5\n");
  const id=await readFile(path.join(a.root,"last-book"),"utf8");
  const native=path.join(a.root,"books",id+".json");
  const items=await readFile(native);
  const keys=["Notebooks/Engineering · "+id+".md","Ink/HTMD_"+id+"_1.svg","FolioPDF/"+id+".folio"];
  const files=["Folio/Engineering/Engineering.md","Folio/Engineering/Pages/Page-001.svg","Folio/Engineering/Pages/Annotations.folio"];
  await a.sync();await b.sync();
  const peer=path.join(b.root,"books",id+".json");
  assert.deepEqual(JSON.parse(await readFile(peer)),JSON.parse(items));
  for (const name of files) assert.deepEqual(await readFile(b.file(name)),await readFile(a.file(name)));
  assert.equal((await a.use(library+select+tap(60,435)+confirm)).pending,1);
  await a.sync();await b.sync();
  await assert.rejects(readFile(native),{code:"ENOENT"});
  for (const name of files){
    await status(404,send("GET",keys[files.indexOf(name)]));
    assert.deepEqual(await readFile(b.file("Archive/"+name)),await readFile(a.file("Archive/"+name)));
    await assert.rejects(readFile(b.file(name)),{code:"ENOENT"});
  }
  assert.equal((await b.use(restore)).pending,1);
  await b.sync();
  // A is offline for more than 30 days. B restored on time, so A must keep its private original.
  const delayed=await a.index();
  delayed.records["b:"+id].deleted-=31*86400000;
  await writeFile(path.join(a.root,"trash-v1.json"),JSON.stringify(delayed));
  await a.sync();
  assert.deepEqual(await readFile(native),items);
  for(const name of files) assert.deepEqual(await readFile(b.file(name)),await readFile(a.file(name)));
  assert.deepEqual(JSON.parse(await readFile(peer)),JSON.parse(items));
  // Deleting via the vault index must also remove the new editable notebook.
  assert.equal((await b.use(findNote(files[0])+select+tap(77,156)+confirm)).pending,1);
  await b.sync();await a.sync();
  await assert.rejects(readFile(native),{code:"ENOENT"});
  for(const name of files) await assert.rejects(readFile(a.file(name)),{code:"ENOENT"});
  assert.equal((await a.use(restore)).pending,1);
  await a.sync();await b.sync();
  assert.deepEqual(await readFile(native),items);
  for(const name of files) assert.deepEqual(await readFile(b.file(name)),await readFile(a.file(name)));
}));

test("One selection moves two vault files, keeps a third and restores the pair on the peer",{skip:!bin},()=>withDevices(async(a,b)=>{
  const names=["00 A.md","00 B.md","00 C.md"];
  for(const name of names) await writeFile(a.file(name),name);
  await a.sync();await b.sync();
  assert.equal((await b.use(findNote("00")+select+tap(70,156)+tap(70,209)+confirm)).pending,2);
  await b.sync();await a.sync();
  for(const dev of [a,b]) {
    for(const name of names.slice(0,2)) await assert.rejects(readFile(dev.file(name)),{code:"ENOENT"});
    assert.equal(await readFile(dev.file(names[2]),"utf8"),names[2]);
  }
  assert.equal((await a.use(library+tap(85,948)+tap(90,262)+tap(66,103)+tap(66,156)+confirm)).pending,2);
  await a.sync();await b.sync();
  for(const dev of [a,b]) for(const name of names) assert.equal(await readFile(dev.file(name),"utf8"),name);
}));

const exchange=async changes=>(await status(200,send("POST",".folio-trash",JSON.stringify({version:1,changes}),{"Content-Type":"application/json"}))).json();
test("Nested source, reader tasks and external edits round-trip through R2", {skip:!bin},()=>withDevices(async(a,b)=>{
  const file="Research/Launch plan.md";
  const paste=s=>"paste "+Buffer.from(s).toString("hex")+"\n";
  const ok=tap(664,40);
  const make=vault+tap(184,103)+paste("Research")+ok+tap(71,103)+paste("Launch plan")+ok;
  const body="\n- [ ] Read [[Questions]]\n";
  assert.equal((await a.use(make+paste(body)+ok)).mdFile,file);
  const original="# Launch plan\n\n"+body;
  assert.equal(await readFile(a.file(file),"utf8"),original);
  await a.sync(); await b.sync();
  assert.equal(await readFile(b.file(file),"utf8"),original);
  const reader=findNote(file)+tap(80,157);
  const state=await b.use(reader+tap(59,175));
  assert.equal(state.menu,"reader");
  const edited=original.replace("[ ]","[x]");
  assert.equal(await readFile(b.file(file),"utf8"),edited);
  await b.sync(); await a.sync();
  assert.equal(await readFile(a.file(file),"utf8"),edited);
  const fromDesktop=edited+"**Edited externally**";
  await writeFile(a.file(file),fromDesktop);
  await a.sync();await b.sync();
  assert.equal(await readFile(b.file(file),"utf8"),fromDesktop);
  assert.equal((await b.use(reader)).mdFile,file);
}));

test("WebDAV conditional Trash, duplicate delivery, stale restore and concurrent requests",async()=>{
  const name="guarded.md",key="f:"+name;
  const created=await status(201,send("PUT",name,"one"));
  await status(412,send("DELETE",name,undefined,{"If-Match":'"wrong"'}));
  await status(204,send("DELETE",name,undefined,{"If-Match":created.headers.get("etag")}));
  await status(404,send("GET",name));
  const first=(await exchange([])).entries.find(e=>e.key===key);
  const undo={key,title:name,base:first.rev,rev:"a".repeat(32),deleted:0};
  assert.deepEqual((await exchange([undo])).stale,[]);
  assert.deepEqual((await exchange([undo])).stale,[]);
  const again={key,title:name,base:undo.rev,rev:"b".repeat(32),deleted:Date.now()};
  const other={...again,key:"f:other.md",base:"",rev:"e".repeat(32)};
  await Promise.all([exchange([again]),exchange([other])]);
  const stale=await exchange([{...undo,rev:"d".repeat(32)}]);
  assert.deepEqual(stale.stale,[key]);
  assert(stale.entries.some(e=>e.key===other.key));
  await status(404,send("GET",name));
  assert(!(await (await send("PROPFIND","",undefined,{Depth:"1"})).text()).includes(name));
});
test("R2 cron removes only expired data. Expired paths resist offline resurrection",async()=>{
  const changes=[];
  for (const days of [29,30]){
    const name=days+".md";
    await status(201,send("PUT",name,"keep "+days));
    changes.push({key:"f:"+name,base:"",rev:String(days).repeat(16),title:name,deleted:Date.now()-days*86400000});
  }
  const snapshot=await exchange(changes);
  assert(snapshot.entries.find(e=>e.key==="f:30.md").expired);
  assert(!snapshot.entries.find(e=>e.key==="f:29.md").expired);
  const res=await fetch(new URL("/cdn-cgi/handler/scheduled?cron=17+3+*+*+*",url));
  assert.equal(res.status,200,await res.text());
  assert.equal(await store.head("vault/30.md"),null);
  assert(await store.head("vault/29.md"));
  assert(await store.head("vault/guarded.md"));
  const result=await exchange(changes.map(c=>({...c,deleted:0,base:c.rev,rev:"f".repeat(32)})));
  assert.deepEqual(result.stale,["f:30.md"]);
  await status(409,send("PUT","30.md","old"));
  await status(200,send("GET","29.md"));
});

test("PDF original, companion, dated index and pages share one retention record",async()=>{
  const id="20260101-131213-0123", key="b:"+id;
  const names=["FolioPDF/"+id+".pdf","FolioPDF/"+id+".folio",
    "Notebooks/Planner - "+id+".md","Ink/HTMD_"+id+"_5.svg","Ink/HTMD_"+id+"_7_12345.png"];
  for(const dir of ["FolioPDF","Notebooks","Ink"])assert([201,405].includes((await send("MKCOL",dir)).status));
  const res=await status(207,send("PROPFIND","",undefined,{Depth:"0"}));
  assert.equal(res.headers.get("X-Folio-PDF"),"1");
  for(const name of names)await status(201,send("PUT",name,"test",{"If-None-Match":"*"}));
  const tag=(await send("HEAD",names[0])).headers.get("ETag");
  await status(412,send("PUT",names[0],"replacement",{"If-Match":tag}));
  await status(409,send("PUT","Archive/Folio/file.md","archived"));
  await status(415,send("PUT","Other.folio","x"));
  const change={key,base:"",rev:"8".repeat(32),deleted:Date.now(),title:"Planner"};
  await exchange([change]);
  for(const name of names)await status(404,send("GET",name));
  const restored={...change,base:change.rev,rev:"9".repeat(32),deleted:0};
  await exchange([restored]);
  for(const name of names)await status(200,send("GET",name));
  await exchange([{...change,base:restored.rev,rev:"a".repeat(32),deleted:Date.now()-31*86400000}]);
  const cron=await fetch(new URL("/cdn-cgi/handler/scheduled?cron=17+3+*+*+*",url));
  assert.equal(cron.status,200);
  for(const name of names)assert.equal(await store.head("vault/"+name),null);
});

test("Confirmed vault reset isolates stale clients, purges only Folio and is idempotent",async()=>{
  const initial="0".repeat(32), client={"X-Folio-Reset":"1"}, route=".folio-reset";
  const check=async()=>await (await status(200,send("GET",route,null,client))).json();
  assert.equal((await check()).generation,initial);
  const headers={...client,"Content-Type":"application/json","If-Match":'"'+initial+'"'};
  const reset=(body,h=headers)=>send("POST",route,JSON.stringify(body),h);
  const data={version:1,request:"1".repeat(32),confirm:"ERASE SHARED VAULT"};
  await store.put("unrelated/file.md","outside");
  await store.put("folio-control/unrelated.json","outside");
  await store.put("vault/FolioPDF/x.pdf","pdf");
  await store.put("vault/FolioPDF/x.folio","ink");
  await store.put("vault/Archive/Folio/test.md","deleted");
  await status(401,fetch(url+route,{method:"POST",body:JSON.stringify(data),headers}));
  await status(428,send("GET",route));
  await status(400,reset({...data,confirm:"clear"}));
  await status(412,reset(data,{...headers,"If-Match":'"obsolete"'}));
  await status(428,reset(data,{...client,"Content-Type":"application/json"}));
  assert(await store.head("vault/FolioPDF/x.pdf"));
  const r=await (await status(200,reset(data))).json();
  assert.notEqual(r.generation,initial);
  assert.equal(r.pending,false);
  assert.equal((await store.list({prefix:"vault/"})).objects.length,0);
  assert.equal(await store.head("folio-control/trash-v1.json"),null);
  assert(await store.head("unrelated/file.md"));
  assert(await store.head("folio-control/unrelated.json"));
  await status(409,send("PROPFIND","",null,{Depth:"1"}));
  const root=await status(207,send("PROPFIND","",null,{...client,Depth:"1"}));
  assert.equal(root.headers.get("X-Folio-Generation"),r.generation);
  for(const h of [{},{"X-Folio-Generation":initial}]){
    await status(409,send("PUT","stale.md","old",h));
    await status(409,send("MKCOL","stale",null,h));
    await status(409,send("POST",".folio-trash",JSON.stringify({version:1,changes:[]}),h));
  }
  const active={...client,"X-Folio-Generation":r.generation};
  await status(201,send("MKCOL","Fresh",null,active));
  await status(201,send("PUT","Fresh/Hello.md","new",active));
  assert.match(await(await status(207,send("PROPFIND","Fresh/",null,active))).text(),/Hello.md/);
  assert.equal((await(await status(200,reset(data))).json()).generation,r.generation);
  await status(412,reset({...data,request:"2".repeat(32)}));
  assert.equal(await (await status(200,send("GET","Fresh/Hello.md",null,active))).text(),"new");
  await status(200,reset({...data,request:"2".repeat(32)},{...headers,"If-Match":'"'+r.generation+'"'}));
  await status(409,send("PUT","Fresh/Hello.md","stale",active));
  assert.equal((await store.list({prefix:"folio-vaults/"+r.generation+"/"})).objects.length,0);
  assert(await store.head("unrelated/file.md"));
});

test("Daily cleanup resumes a reset after an interruption without touching the fresh vault",async()=>{
  const generation="a".repeat(32),previous="b".repeat(32),request="c".repeat(32);
  const state={version:1,generation,previous,request};
  await store.put("folio-control/reset-v1.json",JSON.stringify(state));
  const old="folio-vaults/"+previous+"/Old.md",current="folio-vaults/"+generation+"/New.md";
  const journal="folio-control/trash-"+previous+".json";
  await store.put(old,"old");
  await store.put(journal,"[]");
  await store.put(current,"fresh");
  const client={"X-Folio-Reset":"1"};
  const receipt=async code=>(await status(code,send("GET",".folio-reset",null,client))).json();
  assert.equal((await receipt(202)).pending,true);
  await status(409,send("PUT","late.md","stale",{"X-Folio-Generation":previous}));
  await status(409,send("POST",".folio-reset",JSON.stringify({version:1,request:"d".repeat(32),
    confirm:"ERASE SHARED VAULT"}),{...client,"If-Match":'"'+generation+'"',"Content-Type":"application/json"}));
  await status(200,fetch(new URL("/cdn-cgi/handler/scheduled?cron=17+3+*+*+*",url)));
  assert.deepEqual(await receipt(200),{version:1,generation,request,pending:false});
  assert.equal(await store.head(old),null);
  assert.equal(await store.head(journal),null);
  assert.equal(await (await store.get(current)).text(),"fresh");
});
