// Original pen illustrations. The second pass and broken hatches keep the lines irregular.
const yellow='#aaa', black='#141414';
function line(d,w=3,col=black,fill='none',extra=''){return '<path d="'+d+'" stroke="'+col+'" stroke-width="'+w+'" fill="'+fill+'" '+extra+'/>'}
function scratch(d,w=3,c=black){return line(d,w,c)+line(d,0.85,c,'none','transform="translate(1.15,1.4)" opacity=".65"')}
function flecks(x,y,s=1){return '<g transform="translate('+x+' '+y+') scale('+s+')">'+scratch('M0 0 Q7 -1 11 -16 Q11 -2 22 1 Q12 2 10 15 Q8 2 0 0Z',2.2)+'</g>'}
function titleArt(){
return '<g transform="rotate(-2 250 50)">'+
 line('M54 73 Q165 67 244 72 T460 70 L456 84 Q296 88 177 84 L49 88Z',1,'#ffe384','#ffe384')+
 line('M46 81 Q183 76 256 80 T463 78',6,'#ffdc59','none','opacity=".62"')+
 '<text text-anchor="middle" x="255" y="79" font-family="Caveat" font-weight="700" font-size="69" letter-spacing="-1" fill="#191a19">The creative loop</text>'+
 scratch('M20 63l-19 -8 M29 48Q23 34 17 29 M45 39l-2 -18 M480 47l7 -17 M492 61l20 -13 M497 75l14 1',3.1)+'</g>'}
function idea(){
let out='<g transform="rotate(-12 105 98)">';
// irregular yellow wash and highlights
out+=line('M83 140 C87 120 43 107 51 64 C57 31 89 21 116 26 C157 29 171 69 154 99 C146 116 129 121 126 139 Q109 146 83 140Z',2,yellow,'#efefec');
out+=line('M65 99 Q84 124 149 64 Q115 95 76 111 M80 122 L146 81 M84 132 L139 101 M90 139 L129 117 M95 141 L122 130',9,'#c1c1c1','none','opacity=".67"');
out+=scratch('M83 141 C83 121 46 107 51 68 C54 39 78 23 106 24 C135 25 160 43 159 75 C159 109 128 118 127 139 Q114 144 83 141Z',3.5);
out+=line('M53 64 Q58 29 96 22 M157 91 Q150 105 138 116 M85 141 Q86 132 76 121',1.2);
out+=scratch('M99 139 Q98 112 85 89 C77 73 78 113 100 96 C112 85 105 76 100 82 C89 96 120 108 126 85 Q129 76 122 87 Q111 105 110 140',2.6);
out+=line('M64 72Q66 52 82 45 M90 41l5 -1',6,'#fffdf5');
out+=line('M84 144 Q80 146 85 151 L88 165 C91 175 118 174 122 166 L126 145Z',2.7,black,'#fffdf6');
out+=line('M81 146 Q97 151 126 144 M83 154 Q103 159 126 151 M86 162 Q102 166 123 159 M94 172 Q105 192 117 171Z',3.4,black);
out+=line('M92 171q13 14 24 0Z',2,black,black);
for(let i=0;i<11;i++)out+=line('M'+(86+i*2.9)+' 147 l'+(3+i%4)+' '+(21+i%3),i%3==0?1.8:1.1);
out+=scratch('M33 97l-17 5 M30 72L5 68 M38 41L18 26 M66 18L58 4 M101 8V-10 M135 12l7 -14 M164 34l19 -17 M178 66l22 -4 M175 97l18 8 M158 120l11 12 M49 124l-13 10',3.5);
out+=line('M70 104q4 8 13 13 M66 104l9 12 M74 105l5 7 M145 60l3 9',1.4);
return out+'</g>'}
function tangle(){
let out='';
out+=line('M-2 124C-3 112 8 104 23 107C47 110 76 151 107 145C139 140 190 58 153 35C105 5 11 72 34 110C60 157 147 139 176 98C200 67 128 14 104 45C83 72 94 155 136 162C177 172 176 33 119 23C71 16 49 89 72 128C82 151 160 113 162 75C164 27 39 60 47 113C57 169 154 146 170 99C187 51 83 20 68 55C44 111 185 150 194 92',2.9);
out+=line('M41 63C37 89 63 136 125 134C178 133 193 75 151 56C117 40 30 90 54 130C79 174 149 91 130 35C119 -1 37 63 69 118C87 146 134 166 149 122C161 87 122 38 71 34C31 30 30 116 95 117C144 117 176 42 138 45C98 48 40 145 99 157C154 168 211 64 159 62C118 61 60 131 51 92C43 61 132 36 149 82C160 116 93 139 97 87C103 29 173 50 169 99C165 134 123 139 110 100C100 75 179 94 186 115Q195 134 213 101',3.1);
out+=line('M41 108 C39 128 83 163 125 137 S156 48 101 58 S53 119 130 121 S177 13 103 39 S105 169 147 129 M54 67 C58 45 172 37 164 102 C155 162 62 121 72 85 C79 45 158 21 127 98 C106 149 62 142 60 107',1.6);
out+=line('M19 116C65 124 87 33 107 42 C135 55 77 130 112 127 Q136 126 155 102 Q178 76 198 80',6,'#999');
out+=line('M52 114Q60 126 74 132 M140 71Q156 89 143 116 M94 77C73 101 86 114 115 109Q147 104 158 75 M51 91L64 118 M181 96 Q184 76 162 61',2.6);
out+=scratch('M38 36l-14 -13 M48 26l-1 -15 M24 47l-14 -4 M175 145l12 9 M165 153l5 11',2.6);
return out}
function flight(){
let out='<g transform="rotate(-5 110 90)">';
out+=line('M7 82L218 8 L154 164L88 123L54 152L55 109Z',3,black,'#fffefa');
out+=line('M54 109L216 9L85 120L54 152Z',2,black,'#ccc');
out+=line('M56 110L204 17 L80 119 L55 151Z',2,black,'#ccc');
out+=line('M88 123L55 151L79 118Z',3,black,black);
out+=scratch('M5 82Q128 40 218 8 Q178 105 154 165 Q117 139 79 118L218 8M7 83Q23 92 55 109 L214 11M55 108L54 152L88 124M55 149L79 119',3.3);
out+=line('M78 122L184 36 M4 80L56 111 M146 155l8 6 37-86M69 105L179 34 M91 118L207 21',1.3);
for(let i=0;i<15;i++)out+=line('M'+(58+i*4)+' '+(111-i*2.55)+' l'+(1+i%3)+' '+(25-i*1.3),1.5);
out+=line('M104 54 L181 25 M31 79L62 68 M124 136l25 16 M146 147l8 5 M148 143l7 5 M153 141l4 4',1.35);
out+=scratch('M24 115l-24 11 M37 128l-48 26 M38 146l-15 10',2.7);
return out+'</g>'}
function sketch(which){
switch(which){
case 'title':return titleArt().replace(/<path [^>]+\/><path [^>]+\/>/,'')+scratch('M48 97Q192 81 460 92 M105 103 Q235 90 355 97',2.7);
case 'bulb':return idea();
case 'ball':return tangle();
case 'plane':return flight();
case 'arrow1':return scratch('M4 49Q58 1 128 39 M109 11Q114 22 129 39 L99 46',3.0);
case 'arrow2':return scratch('M2 20Q63 61 130 16 M100 12L131 15Q124 27 116 42',3.0);
case 'cycle':return line('M652 3 C628 56 509 69 441 68 M217 68 C140 70 42 53 8 7',2.9,black,'none','stroke-dasharray="9 10"')+scratch('M7 34L6 5L33 15',3)+
'<text x="332" y="79" text-anchor="middle" font-family="Caveat" font-weight="550" font-size="34" transform="rotate(-2 332 79)" fill="#292929">Reflect &amp; repeat</text>';
case 'spark':return flecks(0,19,1.1)+flecks(23,3,.6);
}
return ''}
function tasksArt(kind){
 if(kind==='divider')return scratch('M0 1Q210 -1 410 1 T840 0',1.4,'#474747');
 if(kind==='week')return scratch('M0 2Q105 -7 209 -1 M18 8Q123 2 170 5',2.2);
 if(kind==='reminder'){
 let s='<g transform="rotate(6 125 117)">';
 s+=line('M5 8 L231 6L230 192 L187 231 L5 230 Z',2.9,'#222','#fcfcfb');
 for(let i=0;i<8;i++)s+=line('M'+(233+i*1.15)+' 13 L'+(234+i*1.15)+' 196 L'+(194+i*1.3)+' '+(233+i*.95)+' L16 '+(233+i*.95),1.4,'#252525');
 s+=line('M230 190 Q210 196 185 188 Q191 216 186 231 Z',3,'#222','#c4c4bf');
 s+=scratch('M219 193l-29 25M211 194l-21 18 M203 193l-12 11 M196 193l-5 5',1.6);
 s+=line('M54 -7L62 -4L65 -8L69 -5L74 -10L78 -7L188 -17 L184 -11L190 -9L185 -1 L191 1L188 6L192 11L188 15 L61 28 L64 20L59 19L61 12L57 10L62 5Z',1.6,'#676767','#ddd');
 for(let i=0;i<18;i++)s+=line('M'+(65+6.7*i)+' '+(21-i*.48)+'l10 -22',1.2,'#888');
 s+='<g transform="rotate(-9 123 106)"><text font-family="Caveat" font-size="54" font-weight="650" text-anchor="middle" x="116" y="98" fill="#181818">Stay</text><text font-family="Caveat" font-size="52" font-weight="630" text-anchor="middle" x="118" y="149" fill="#181818">curious!</text>'+scratch('M51 167Q122 156 183 165 M67 172Q112 166 158 171',2.2)+'</g></g>';
 return s+scratch('M250 39l12 -25M265 51l26 -14M269 68l21 2',3);
 }
 return '';
}
function task(o){return '<g data-tick="1" style="cursor:pointer"><rect width="532" x="-6" y="-39" height="57" fill="transparent"/>'+scratch('M0 -27 Q16 -29 29 -28 L30 1 L0 1 Z',2.4)+
 (o.done?scratch('M4 -17L14 -4Q27 -25 39 -37',4):'')+
 '<text x="55" y="1" font-size="39" font-family="Caveat" fill="'+(o.done?'#585858':'#191919')+'" font-weight="520">'+esc(o.t)+'</text>'+
 (o.done?scratch('M50 -8L432 -16',2.2,'#404040'):'')+'</g>'}
