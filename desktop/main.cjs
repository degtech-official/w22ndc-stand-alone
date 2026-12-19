const { app, BrowserWindow, ipcMain, utilityProcess, Menu, clipboard } = require('electron')
const { join } = require('node:path')
const { writeFileSync } = require('node:fs')
const smoke=process.argv.includes('--smoke')
let main,engine,closing=false
if(smoke){
  app.disableHardwareAcceleration()
  app.commandLine.appendSwitch('disable-renderer-backgrounding')
}
function quit(code=0){
  closing=true
  engine?.kill()
  app.exit(code)
}
app.whenReady().then(async()=>{
  Menu.setApplicationMenu(null)
  main=new BrowserWindow({
    title:'W22NDC Stand-alone '+app.getVersion(),width:1400,height:875,minWidth:1000,minHeight:660,
    backgroundColor:'#071b3a',show:!smoke,icon:join(__dirname,'menu','mark.png'),
    webPreferences:{contextIsolation:true,sandbox:true,nodeIntegration:false,
      preload:join(__dirname,'preload.cjs'),backgroundThrottling:false,devTools:false}
  })
  const web=main.webContents
  web.session.setPermissionRequestHandler((_w,_p,done)=>done(false))
  web.session.setPermissionCheckHandler(()=>false)
  web.setWindowOpenHandler(()=>({action:'deny'}))
  web.on('will-navigate',e=>e.preventDefault())
  web.on('render-process-gone',()=>quit(2))
  await main.loadFile('index.html')
  engine=utilityProcess.fork(join(__dirname,'core.cjs'),[],{serviceName:'W22NDC Simulation'})
  engine.on('exit',code=>{if(!closing)quit(code||2)})
  let multiplayer=false
  engine.on('message',async m=>{
    if(closing || web.isDestroyed())return
    web.send('result',m)
    if(!smoke)return
    if(m.kind==='home'){
      multiplayer=m.value.network
      setTimeout(async()=>{
        const visible=await web.executeJavaScript("document.querySelector('[data-do=solo]')?.click();document.title")
        if(!visible)quit(4)
      },400)
    }else if(m.kind==='world' && m.value.tick>=18 && !closing){
      const ok=await web.executeJavaScript("!!document.querySelector('canvas') && document.querySelectorAll('[data-unit]').length>=2")
      const data={version:app.getVersion(),cpu:process.arch,os:process.platform,network:multiplayer,tick:m.value.tick,ok}
      writeFileSync(join(app.getPath('userData'),'smoke.json'),JSON.stringify(data))
      console.log('W22NDC_SMOKE',JSON.stringify(data))
      quit(ok?0:5)
    }
  })
  ipcMain.on('action',(e,m)=>{
    if(e.sender!==web || e.senderFrame!==web.mainFrame || !m)return
    if(m.kind==='copy' && typeof m.text==='string' && m.text.length<128)clipboard.writeText(m.text)
    else if(m.kind==='quit')main.close()
    else if(['open','ready','start','order','leave','edit','again','newSeed'].includes(m.kind))engine.postMessage(m)
  })
  main.on('close',()=>{closing=true;engine?.kill()})
  if(smoke)setTimeout(()=>quit(6),30000).unref()
}).catch(e=>{console.error(e);quit(2)})
app.on('window-all-closed',()=>quit())
