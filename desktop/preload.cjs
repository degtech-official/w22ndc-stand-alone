const { contextBridge,ipcRenderer }=require('electron')
contextBridge.exposeInMainWorld('client',{
  send:data=>ipcRenderer.send('action',data),
  listen:fn=>ipcRenderer.on('result',(_e,message)=>fn(message))
})
