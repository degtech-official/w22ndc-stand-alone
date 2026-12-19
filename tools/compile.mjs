import { build } from 'esbuild'
import { readFileSync, mkdirSync, copyFileSync, existsSync } from 'node:fs'
import { resolve } from 'node:path'
const pkg=JSON.parse(readFileSync('package.json','utf8'))
mkdirSync('build/app',{recursive:true})
await build({
  entryPoints:['core/desktop.mjs'],bundle:true,format:'cjs',platform:'node',minify:true,
  target:'node24',define:{APP_VERSION:JSON.stringify(pkg.version)},
  legalComments:'eof',outfile:resolve('build/app/core.cjs')
})
