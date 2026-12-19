import { readFileSync, mkdirSync, existsSync } from 'node:fs'
import { resolve, dirname } from 'node:path'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('../',import.meta.url)))
const pkg=JSON.parse(readFileSync('package.json','utf8'))
const [name,version]=pkg.packageManager.split('@')
if(name!=='pnpm' || version!=='11.25.0')throw Error('Unknown package manager')
const folder=resolve('.cache','pnpm-'+version)
const archive=folder+'.tgz'
const sha512='XN6SW08HX3Jetx+64YpC/+eEUkeJ8ZthxzHLhyHsKKruFg4BqNWvT+2ypCzb8wDv4j2zVrDUoXtNY+EfirfJVg=='
function run(file,args) {
  const r=spawnSync(file,args,{stdio:'inherit',windowsHide:true})
  if(r.error)throw r.error
  if(r.status!==0)throw Error('Command failed: '+file)
}
function verified(){
  return existsSync(archive) && createHash('sha512').update(readFileSync(archive)).digest('base64')===sha512
}
mkdirSync(folder,{recursive:true})
if(!verified())run('curl',['-fsSL','--retry','3','https://registry.npmjs.org/pnpm/-/pnpm-'+version+'.tgz','-o',archive])
if(!verified())throw Error('pnpm archive integrity mismatch')
run('tar',['-xzf',archive,'-C',folder])
const bin=resolve(folder,'package','bin','pnpm.mjs')
run(process.execPath,[bin,'install','--frozen-lockfile','--ignore-scripts','--prefer-offline'])
run(process.execPath,['tools/package.mjs'])
