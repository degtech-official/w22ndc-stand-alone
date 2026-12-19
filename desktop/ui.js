'use strict'
const $=q=>document.querySelector(q)
const main=$('#main'), statusLine=$('#status')
const escapeHtml=x=>String(x).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;')
const send=(kind,data={})=>window.client.send({kind,...data})
const btn=(action,text,attr='')=>'<button data-do="'+action+'" '+attr+'>'+text+'</button>'
const order=(type,data={})=>send('order',{cmd:{type,...data}})
let home,room,world,map,player='Север',mode='',selected=0,clock,marks=[],lastLayout=''
let cam={x:0,y:0,span:106000}
const names=['Голубой','Красный','Зелёный','Жёлтый']
const colors=['#76e3ff','#ff776e','#6fe6a3','#ffc762']
const errors={OFFLINE:'Нет связи с комнатой',RULES:'В комнате другая версия игры',FULL:'Все места заняты',
 CORE_PROTECTED:'Сетевая игра недоступна. Ядро не прошло проверку.',RADIO:'Нет связи с дроном',SEED:'Введите целое число от 0 до 18446744073709551615',
 ADDRESS:'Проверьте IP и порт',NAME:'Укажите имя игрока',EADDRINUSE:'Этот порт уже занят',ECONNREFUSED:'По этому адресу нет открытой комнаты',
 INVALID_INTENT:'Отклонён недопустимый приказ',DIVERGENCE:'Расчёты игроков разошлись',NO_QUORUM:'Связь потеряна. Результат не подтверждён',
 CONFLICT:'Получены противоречивые приказы',OTHER_RULES:'У подключившегося игрока другие правила',VOTE:'Приказы игроков разошлись'}
function notify(message){
 const box=$('#notice')
 box.hidden=false
 box.textContent=message
 clearTimeout(clock)
 clock=setTimeout(()=>box.hidden=true,5500)
}
function menu() {
 mode='home'
 statusLine.textContent='Проверочная сборка'
 main.innerHTML='<div class="wrap"><div class="copy"><div class="tag">W22NDC</div><h1>Stand-alone</h1><p>Полное уничтожение · 2–4 игрока</p><div class="menu">'+
 btn('solo','▷　Играть с компьютером','class="primary"')+
 btn('host','＋　Создать матч',home.network?'':'disabled')+btn('join','↗　Подключиться',home.network?'':'disabled')+
 btn('quit','Выход','class="ghost"')+'</div></div><div class="film"><div><video muted autoplay loop playsinline src="menu/stand.mp4"></video></div><span class="mono">M-01　Сборщик</span></div></div>'+
 '<footer>'+(home.network?'Прямое соединение по IP и порту　·　Тестовое тактическое поле':'Сетевая игра недоступна. Проверьте подпись ядра.')+'</footer>'
}
function setup(action) {
 mode=action
 const joining=action==='join'
 main.innerHTML='<div class="wrap"><div class="panel"><div class="tag">Полное уничтожение</div><h2>'+(joining?'Подключиться':'Создать матч')+
 '</h2><label>Имя<input id="name" maxlength="24" value="'+escapeHtml(player)+'"></label><div class="row">'+
 (joining?'<label>IP-адрес<input id="ip" placeholder="192.168.1.15"></label>':'<label>Сид матча<input id="seed" inputmode="numeric" value="'+home.seed+'"></label>')+
 '<label>Порт<input id="port" inputmode="numeric" value="22440"></label></div><div class="row">'+btn('open',joining?'Подключиться':'Открыть комнату','class="primary"')+btn('back','Назад')+'</div></div></div>'
}
function lobby(){
 const current=mode==='lobby' && $('#seed')?.value
 const pos=document.activeElement?.id
 mode='lobby'
 const me=room.players[room.side]
 statusLine.textContent=room.address
 main.innerHTML='<div class="wrap"><div class="panel"><span class="tag">Плато　·　768 × 768 м</span><h2>Полное уничтожение</h2>'+
 room.players.map((p,i)=>'<div class="person"><span>'+['◆','▲','●','■'][i]+'</span>'+escapeHtml(p.name)+(i===room.side?' · Вы':p.bot?' · Компьютер':p.ping==null?'':' · '+p.ping+' мс')+'<b>'+(p.ready?'✓ Готов':'Ожидание')+'</b></div>').join('')+
 '<div class="row"><label>Сид матча<input id="seed" value="'+escapeHtml(current||room.seed)+'" '+(room.canEdit?'':'readonly')+'></label>'+
 (room.canEdit?btn('apply','Применить')+btn('random','Новый сид'):'')+'</div><div class="row">'+
 (room.canEdit?btn('add','+ Компьютер',room.players.length===4?'disabled':'')+btn('remove','− Компьютер',room.players.at(-1)?.bot?'':'disabled'):'')+
 (room.address?btn('copy','Копировать адрес'):'')+'</div><div class="row">'+btn('ready',me.ready?'Отменить готовность':'Готов','class="primary"')+
 (room.canEdit?btn('start','Начать игру',room.canStart?'class="primary"':'disabled'):'')+btn('leave','Выйти')+'</div></div></div>'
 if(pos==='seed')$('#seed').focus()
}
function open(action) {
 const raw=$('#ip')?.value.trim()||''
 const parts=raw.split(':')
 player=$('#name')?.value.trim()||player
 send('open',{action,name:player,ip:parts[0],port:Number(parts[1]||$('#port')?.value||22440),seed:$('#seed')?.value.trim()||home.seed})
 statusLine.textContent='Подготовка матча…'
}
document.addEventListener('click',event=>{
 const target=event.target.closest('button')
 if(!target)return
 const action=target.dataset.do
 if(target.dataset.unit){selected=Number(target.dataset.unit);hud();return}
 if(target.dataset.build){const i=Number(target.dataset.build);order('build',{name:home.catalog[i].name,items:world.available[i].ids});return}
 if(action==='solo')open('solo')
 else if(action==='host'||action==='join')setup(action)
 else if(action==='open')open(mode)
 else if(action==='back')menu()
 else if(action==='ready')send('ready',{on:!room.players[room.side].ready})
 else if(action==='copy'){send('copy',{text:room.address});notify('Адрес скопирован')}
 else if(action==='random')send('newSeed')
 else if(action==='add'||action==='remove')send('edit',{delta:action==='add'?1:-1})
 else if(action==='apply')send('edit',{seed:$('#seed').value.trim()})
 else if(action==='leave' && mode==='field')$('#confirm').showModal()
 else if(action==='stay')$('#confirm').close()
 else if(action==='exitMatch')send('leave')
 else if(['home','overview'].includes(action))center(action==='overview')
 else if(['stop','scan','return','reload'].includes(action))order(action,{units:[selected]})
 else if(action)send(action)
})
function center(all=false){
 cam=all?{x:0,y:0,span:780000}:{x:world.home.x,y:world.home.y,span:106000}
 draw()
}

function field(){
 mode='field';lastLayout=''
 selected=world.units[0]?.id
 main.innerHTML='<div class="field"><canvas></canvas><div class="dock"><div><h3>Машины</h3><div id="units"></div><p id="unit"></p></div><div><h3 id="stock"></h3><div id="builds"></div><p id="line"></p></div><div><h3>Приказы</h3><div id="orders">'+
 btn('stop','Стоп · X')+btn('scan','Скан')+btn('return','На базу')+btn('reload','Магазин')+btn('home','Центр')+btn('overview','Карта · Tab')+btn('leave','Выйти')+
 '</div><p>ЛКМ выбирает дрон. ПКМ отдаёт приказ. Колесо меняет масштаб.</p></div></div></div><div class="pause" hidden>Восстанавливаем связь…</div>'+
 '<dialog id="confirm"><h3>Закончить участие в матче?</h3><div class="row">'+btn('stay','Продолжить')+btn('exitMatch','Сдаться и выйти')+'</div></dialog>'
 const cv=$('canvas')
 const at=(e)=>{const r=cv.getBoundingClientRect();return {x:e.clientX-r.left,y:e.clientY-r.top}}
 const where=({x,y})=>({x:Math.round(cam.x+(x-cv.clientWidth/2)*cam.span/cv.clientHeight),y:Math.round(cam.y+(y-cv.clientHeight/2)*cam.span/cv.clientHeight)})
 let grab
 cv.onpointerdown=e=>{
  const mouse=at(e)
  const hit=marks.slice().reverse().find(p=>Math.hypot(mouse.x-p.x,mouse.y-p.y)<p.r)
  if(e.button===0 && hit?.type==='unit'){selected=hit.id;hud();return}
  if(e.button===0 || e.button===1){grab=mouse;cv.setPointerCapture(e.pointerId);return}
  if(e.button!==2 || !selected)return
  const units=[selected]
  if(hit?.type==='pile')order('collect',{units,target:hit.id})
  else if(hit?.type==='shop')order('deliver',{units})
  else if(hit?.type==='enemy')order('attack',{units,target:hit.id})
  else if(hit?.type==='unit')order('guard',{units,target:hit.id})
  else order('move',{units,...where(mouse),append:e.shiftKey})
 }
 cv.onpointermove=e=>{
   if(!grab)return
   const q=at(e)
   cam.x=Math.round(cam.x+(grab.x-q.x)*cam.span/cv.clientHeight)
   cam.y=Math.round(cam.y+(grab.y-q.y)*cam.span/cv.clientHeight)
   grab=q
   draw()
 }
 cv.onpointerup=cv.onpointercancel=()=>grab=null
 cv.oncontextmenu=e=>e.preventDefault()
 cv.onwheel=e=>{
   e.preventDefault()
   const p=at(e),a=where(p)
   cam.span=Math.max(48000,Math.min(800000,cam.span*Math.exp(e.deltaY*.0012)))
   const b=where(p);cam.x+=a.x-b.x;cam.y+=a.y-b.y;draw()
 }
 center()
}
function hud(){
 const picked=world.units.find(u=>u.id===selected)
 const key=JSON.stringify([selected,world.units.map(u=>u.id),world.available.map(k=>k.error)])
 if(lastLayout!==key){
  $('#units').innerHTML=world.units.map(u=>'<button data-unit="'+u.id+'" class="'+(u.id===selected?'active':'')+'">'+escapeHtml(u.name)+'</button>').join('')
  $('#builds').innerHTML=world.available.map((f,i)=>'<button data-build="'+i+'" '+(f.error?'disabled':'')+' title="'+escapeHtml(home.catalog[i].name)+'">'+home.catalog[i].name+'</button>').join('')
  lastLayout=key
 }
 $('#unit').textContent=picked?('Прочность '+picked.hp+' / '+picked.maxHp+'　·　'+(picked.linked?'Связь есть':'Нет связи')+'　·　'+(picked.weapon?'Боезапас '+picked.rounds:'Груз '+picked.cargo.length)):'Выберите машину'
 $('#stock').textContent='Цех　·　Детали '+world.warehouse.length+'　·　Линии '+world.lines.length
 const j=world.lines[0]?.job
 $('#line').textContent=j?(j.name+' · '+(j.blocked?'Ворота заняты':Math.ceil(j.remaining/60)+' с')):'Для сборки отправьте сборщик к куче «Лёгкое вооружение».'
 const t=Math.floor(world.tick/60)
 statusLine.textContent=names[world.side]+'　·　Центр '+world.center.hp+' / 1920　·　'+Math.floor(t/60)+':'+String(t%60).padStart(2,'0')
 draw()
}
function draw(){
 const cv=$('canvas')
 if(!cv || !map || !world)return
 const w=cv.clientWidth,h=cv.clientHeight, ratio=Math.min(devicePixelRatio,2)
 if(w<1 || h<1)return
 if(cv.width!==Math.round(w*ratio)||cv.height!==Math.round(h*ratio)){cv.width=Math.round(w*ratio);cv.height=Math.round(h*ratio)}
 const g=cv.getContext('2d')
 g.setTransform(ratio,0,0,ratio,0,0)
 g.fillStyle='#061127';g.fillRect(0,0,w,h)
 cam.x=Math.max(-384000,Math.min(cam.x,384000));cam.y=Math.max(-384000,Math.min(cam.y,384000))
 const k=h/cam.span,x=v=>w/2+(v-cam.x)*k,y=v=>h/2+(v-cam.y)*k
 const c=colors[world.side]
 marks=[]
 for(let j=0;j<128;j++)for(let i=0;i<128;i++){
   const a=x(i*6000-384000),b=y(j*6000-384000)
   if(a>w || b>h || a<-6000*k || b<-6000*k)continue
   const level=world.grid[j*128+i]
   const z=map.heights[257*(j*2+1)+i*2+1]/8000
   g.fillStyle=level===2?'hsl(208 40% '+(20+z*11)+'%)':level===1?'#112f49':'#0a1c36'
   g.fillRect(Math.floor(a),Math.floor(b),Math.ceil(k*6000)+1,Math.ceil(k*6000)+1)
   if(level===2 && k>.003){g.fillStyle='#9ec9e717';g.fillRect(a,b,k*6000,1);g.fillRect(a,b,1,k*6000)}
 }
 for(const r of map.rocks){g.fillStyle='#0a1a2e';g.fillRect(x(r.x-r.w),y(r.y-r.d),2*r.w*k,2*r.d*k)}

 function icon(p,type,color,glyph,title,r=12){
  const a=x(p.x),b=y(p.y)
  if(a< -40 || a>w+40 || b< -40 || b>h+40)return
  g.save();g.translate(a,b);g.fillStyle='#06172c';g.strokeStyle=color;g.lineWidth=1.6
  if(type==='pile'){g.rotate(Math.PI/4);g.fillRect(-r/2,-r/2,r,r);g.strokeRect(-r/2,-r/2,r,r);g.rotate(-Math.PI/4)}
  else{g.beginPath();g.arc(0,0,r,0,Math.PI*2);g.fill();g.stroke()}
  if(p.id===selected){g.beginPath();g.arc(0,0,r+5,0,2*Math.PI);g.stroke()}
  g.textAlign='center';g.fillStyle=color;g.font='600 12px Golos';g.fillText(glyph,0,4)
  if(k>.003 && title){
    g.font='12px Golos';g.lineWidth=4;g.strokeStyle='#091e36';g.strokeText(title,0,r+17)
    g.fillStyle='#edf9ff';g.fillText(title,0,r+17)
  }
  g.restore()
  marks.push({id:p.id,type,x:a,y:b,r:r+5})
 }
 for(const p of world.piles)if(!p.empty)icon(p,'pile',p.label==='Лёгкое вооружение'?'#86ffb0':'#ffce87','',p.label,k>.003?13:5)
 icon(world.center,'base',c,'◆','Центр',Math.max(14,5200*k))
 const s=world.shop
 g.strokeStyle=c;g.fillStyle='#0f2852'
 for(const a of s.lanes){
   const b=x(s.hall.x-s.hall.w),z=y(a.y-3000)
   g.fillRect(b,z,16000*k,6000*k);g.strokeRect(b,z,16000*k,6000*k)
   g.fillStyle=c;g.fillRect(x(a.gate.x)-2,z,4,6000*k);g.fillStyle='#0f2852'
 }
 icon(s.hall,'shop',c,'▤','Цех',13)
 for(const e of world.contacts)if(e.visible)icon(e,'enemy',colors[e.side],e.hull||'◆',e.hp+' ед.')
 for(const u of world.units){
   if(u.id===selected){
     const m=u.queue.find(t=>t.type==='move')
     if(m){
       g.beginPath();g.moveTo(x(u.x),y(u.y));g.strokeStyle=c;g.setLineDash([6,4])
       for(const t of m.route||[m.to])g.lineTo(x(t.x),y(t.y))
       g.stroke();g.setLineDash([])
     }
   }
   icon(u,'unit',c,u.hull,u.name)
 }
 for(const fx of world.effects)if(world.tick-fx.tick<10 && fx.code==='SHOT'){
   g.beginPath();g.strokeStyle='#ffae55';g.moveTo(x(fx.x),y(fx.y));g.lineTo(x(fx.tx),y(fx.ty));g.stroke()
 }
}
window.addEventListener('resize',draw)
window.addEventListener('keydown',e=>{
 if(mode!=='field' || $('#confirm').open)return
 if(e.key==='Tab'){e.preventDefault();center(cam.span<600000)}
 if(e.code==='KeyX' && selected)order('stop',{units:[selected]})
 if(e.key==='Escape')$('#confirm').showModal()
})
window.client.listen(({kind,value})=>{
 if(kind==='home'){home=value;$('#version').textContent=value.version;room=world=map=null;menu()}
 if(kind==='room'){
   const old=room;room=value
   if(value.phase==='lobby' && (mode!=='lobby' || JSON.stringify(old)!==JSON.stringify(value))){
     if(old?.seed!==value.seed && $('#seed'))$('#seed').value=value.seed
     lobby()
   }
   if(mode==='field')$('.pause').hidden=!value.paused
   if(value.phase==='error')menu()
 }
 if(kind==='seed'){if($('#seed'))$('#seed').value=value;send('edit',{seed:value})}
 if(kind==='notice')notify(errors[value.code]||('Сообщение игры · '+String(value.code).slice(0,58)))
 if(kind==='map')map=value
 if(kind==='world'){
   world=value
   if(mode!=='field')field()
   hud()
 }
 if(kind==='result'){
   mode='result'
   const stats=value.stats[room.side]
   main.innerHTML='<div class="wrap"><div class="panel"><div class="tag">Полное уничтожение</div><h2>'+
   (value.incomplete?'Матч прерван':value.winner<0?'Ничья':value.winner===room.side?'Победа':'Поражение')+
   '</h2><p>Доставлено деталей　'+stats.gathered+'　·　Собрано машин　'+stats.built+'　·　Сид　'+room.seed+'</p><div class="row">'+
   (value.incomplete?'':btn('again','Реванш','class="primary"'))+btn('leave','В меню')+'</div></div></div>'
 }
})
