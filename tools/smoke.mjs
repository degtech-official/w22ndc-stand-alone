import { spawnSync } from 'node:child_process'
import { resolve,join } from 'node:path'
import { mkdtempSync,readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'

export function testStart(exe,version) {
  const temp=mkdtempSync(join(tmpdir(),'w22ndc-smoke-'))
  const child=spawnSync(exe,['--smoke','--user-data-dir='+temp],{
    stdio:'inherit',windowsHide:true,timeout:65000
  })
  if(child.error || child.status!==0)throw child.error || Error('Application smoke test failed: '+child.status)
  const result=JSON.parse(readFileSync(join(temp,'smoke.json'),'utf8'))
  if(!result.ok || result.version!==version || result.cpu!==process.arch || result.os!==process.platform || result.tick<18)
    throw Error('Wrong desktop target or simulation failed')
  if(!result.network){
    console.warn('Подпись ядра не подтверждена. Доступна только локальная партия.')
    if(process.env.CI)throw Error('Signed engine differs')
  }
}

if(process.argv[1] && resolve(process.argv[1])===fileURLToPath(import.meta.url)){
  const pkg=JSON.parse(readFileSync('package.json','utf8'))
  const base=resolve('out','W22NDC-'+pkg.version+'-'+process.platform+'-'+process.arch)
  testStart(process.platform==='darwin'?join(base+'.app','Contents','MacOS',pkg.productName):join(base,pkg.productName+'.exe'),pkg.version)
}
