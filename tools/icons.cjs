const fs=require('fs'),{chromium}=require('playwright');
(async()=>{
 const b=await chromium.launch({executablePath:process.env.CHROME||'/usr/bin/chromium',args:['--no-sandbox']});
 try{
 let p=await b.newPage();
 const icons="panel-left plus search star clock-3 network settings-2 hard-drive chevron-down chevron-right chevron-left folder-open folder file-text file-pen-line ellipsis undo-2 redo-2 sparkles x square circle move-up-right minus mouse-pointer-2 hand pen-line highlighter eraser type shapes link-2 minimize maximize pencil copy trash-2 check download grid-2x2 dot notebook-pen folder-input files file-plus-2 arrow-up-right rotate-ccw expand save align-left list-checks scan-text text-cursor-input keyboard settings archive menu eye eye-off circle-help file-image file-down panel-right-open book-open arrow-right scan-line share-2 list message-square-text chevrons-right file search-x lightbulb corner-up-left file-up cloud-refresh cloud refresh-cw calendar-days image arrow-left arrow-up-right arrow-up trash check-square external-link link bookmark move-left rotate-ccw circle-check".split(' ');
 for(let id of [...new Set([...icons,"starred"])]){
 let file=process.argv[2]+'/'+(id=='starred'?'star':id)+'.svg'; if(!fs.existsSync(file))continue;
 let svg=fs.readFileSync(file,'utf8').replace(/currentColor/g,'#121212').replace(/width="24"/,'width="92"').replace(/height="24"/,'height="92"').replace(/stroke-width="2"/,'stroke-width="1.85"');
 if(id=='starred')svg=svg.replace('fill="none"','fill="#161616"')
 let png=await p.evaluate(async svg=>{let a=new Image;a.src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(svg); await a.decode();let c=document.createElement('canvas');c.width=c.height=92;c.getContext('2d').drawImage(a,0,0);return c.toDataURL().split(',')[1]},svg);
 fs.writeFileSync('assets/i-'+id+'.png',Buffer.from(png,'base64'));
 }
 }finally{await b.close()}
})()
