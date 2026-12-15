// Render Folio's original vector illustrations as individual transparent, movable objects.
const fs=require('fs'), {chromium}=require('playwright');
(async()=>{
 const b=await chromium.launch({executablePath:process.env.CHROME||'/usr/bin/chromium',args:['--no-sandbox']});
 try{
 const p=await b.newPage({viewport:{width:744,height:992},deviceScaleFactor:2.5});
 await p.route('http://localhost/**',r=>r.fulfill({body:JSON.parse(fs.readFileSync(process.argv[2],'utf8').split('f.srcdoc=')[1].split('\n')[0].trim().replace(/;$/,'')),contentType:'text/html'}));
 p.on('pageerror',e=>console.error(e.message));await p.goto('http://localhost/');await p.waitForTimeout(550);console.log(await p.evaluate(()=>[document.title,document.body.innerText.slice(0,130),document.querySelectorAll('[data-obj]').length]));await p.evaluate(()=>document.fonts.ready);
 let items=await p.evaluate(()=>{
  const nodes=[...document.querySelectorAll('#objects>[data-obj]')];const out=nodes.map((g,i)=>{let r=g.getBoundingClientRect();return {i,kind:active().objs[i].type,name:active().objs[i].name||'label'+i,x:Math.floor(r.x)-6,y:Math.floor(r.y)-6,w:Math.ceil(r.width)+12,h:Math.ceil(r.height)+12}});
  const css=document.createElement('style');css.textContent='body,html,#paper,#area,#stage,main{background:none!important;background-image:none!important}body *{visibility:hidden!important} #objects [data-export],#objects [data-export] *{visibility:visible!important}';document.head.append(css);
  return out;
 });
 let assets={};
 for (const obj of items) {
  if(obj.kind==='task')continue;
  let {x,y,w:width,h:height,i,name}=obj;
  await p.evaluate(i=>{document.querySelector('[data-export]')?.removeAttribute('data-export');document.querySelector('[data-obj="'+i+'"]').setAttribute('data-export','1')},i);
  let filename='assets/'+name+'.png';
  await p.screenshot({path:filename,clip:{x,y,width,height},omitBackground:true});
  assets[name]=[x,y,width,height];
 }
 console.log(JSON.stringify(assets));fs.writeFileSync('assets/art.json',JSON.stringify(assets));
 }finally{await b.close()}
})()
