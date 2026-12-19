import { packager } from '@electron/packager'
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, writeFileSync, renameSync } from 'node:fs'
import { join, resolve, relative, sep } from 'node:path'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { fileURLToPath } from 'node:url'
import { testStart } from './smoke.mjs'

process.chdir(fileURLToPath(new URL('../',import.meta.url)))
const pkg=JSON.parse(readFileSync('package.json','utf8'))
const {platform,arch}=process
const target=platform+'-'+arch
const runtime='45.8.2'
const hashes={
  "win32-x64": "995589212d0daceb6e37e828dcc565765c343aba9bf2b7acbc4f912c8b1be3b3",
  "darwin-arm64": "4b70082b29acbb746d1a0d4f20290ca7f988f2c07a29a2082b2b3b88bac79b1e",
  "darwin-x64": "5f24b6b10fdc4c40ca1ff4927cc4f7f29a3743f63230a4970d10c282f5b8ab2f"
}
if(!Object.hasOwn(hashes,target))throw Error('Unsupported platform '+target)
function run(cmd,args){
  const child=spawnSync(cmd,args,{stdio:'inherit',windowsHide:true})
  if(child.error)throw child.error
  if(child.status!==0)throw Error('Command failed: '+cmd)
}
const source=resolve('build','app')
const base=resolve('out')
const cache=resolve('.cache','electron')
const zipName='electron-v'+runtime+'-'+target+'.zip'
const zip=join(cache,zipName)
const checkZip=()=>existsSync(zip) && createHash('sha256').update(readFileSync(zip)).digest('hex')===hashes[target]
mkdirSync(cache,{recursive:true})
mkdirSync(base,{recursive:true})
if(!checkZip()){
  console.log('Electron '+runtime+' / '+target)
  run('curl',['-fLsS','--retry','3','https://github.com/electron/electron/releases/download/v'+runtime+'/'+zipName,'-o',zip])
  if(!checkZip())throw Error('Electron SHA-256 mismatch')
}
await import('./compile.mjs')
const name=pkg.productName
const version=pkg.version
for(const f of ['main.cjs','preload.cjs','index.html','ui.js','style.css'])copyFileSync(join('desktop',f),join(source,f))
for(const folder of ['menu','type'])cpSync(join('assets',folder),join(source,folder),{recursive:true})
copyFileSync('release/core.sig',join(source,'core.sig'))
writeFileSync(join(source,'package.json'),JSON.stringify({
  name:pkg.name,version,productName:name,main:'main.cjs',author:pkg.author,description:pkg.description
},null,2))
// Windows can hold the native helpers for a moment after the smoke test.
async function move(from,to) {
  for(let n=0;;n++){
    try {renameSync(from,to);return}
    catch(e) {
      if(n===48 || !['EPERM','EBUSY','EACCES'].includes(e.code))throw e
      await new Promise(resolve=>setTimeout(resolve,250))
    }
  }
}
const stamp='W22NDC-'+version+'-'+target
const scratch=resolve('build','native-'+process.pid)
const [packed]=await packager({
  dir:source,name,out:scratch,arch,platform,asar:true,
  electronZipDir:cache,electronVersion:runtime,
  appBundleId:'ru.sknt.w22ndc.standalone',appVersion:version,
  buildVersion:version.split('-')[0],prune:false,
  executableName:name,appCopyright:'W22NDC',
  ...(platform==='win32'?{win32metadata:{CompanyName:'W22NDC',FileDescription:name+' '+version,ProductName:name}}:{})
})
const mac=platform==='darwin'
const full=mac?join(packed,name+'.app'):packed
if(mac){
  run('codesign',['--force','--deep','--sign','-','--timestamp=none',full])
  run('codesign',['--verify','--deep','--strict',full])
}
const runPath=mac?join('Contents','MacOS',name):name+'.exe'
await testStart(join(full,runPath),version)
const result=join(base,stamp+(mac?'.app':''))
if(!relative(base,result).startsWith('W22NDC-') || relative(base,result).includes(sep))throw Error('Output path')
if(existsSync(result)){
  const prev=resolve('build','previous-'+target+'-'+Date.now()+(mac?'.app':''))
  await move(result,prev)
  try {await move(full,result)} catch(e){await move(prev,result);throw e}
}else await move(full,result)
console.log('Ready: '+(mac?result:join(result,runPath)))
