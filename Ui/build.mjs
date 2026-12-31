import { build } from 'esbuild'
import { mkdir, copyFile, readFile, writeFile, rm } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { createHash } from 'node:crypto'
process.chdir(fileURLToPath(new URL('.', import.meta.url)))
const palette = await readFile('assets/Theme.slint','utf8')
const colors = [...palette.matchAll(/<color>\s+([a-z-]+):\s*(#[a-fA-F0-9]{6});/g)]
if (new Set(colors.map(c => c[1])).size !== 13) throw new Error('Invalid theme')
const vars = colors.map(([,name,hex]) => '--'+name+':'+hex).join(';')
const cascade=await readFile('src/facefinder.bin')
if(createHash('sha256').update(cascade).digest('hex')!=='d8014993e7298c7b1865d1f8b855d6dbf4ec5c808bf879e2091ab6837abf90cd')throw new Error('Invalid local detector')
const outdir = 'build'
await mkdir(outdir,{recursive:true})
await Promise.all([
  build({entryPoints:{focus:'src/focus.ts'},outdir,bundle:true,minify:true,target:'es2020',
    define:{CASCADE:JSON.stringify(cascade.toString('base64'))}}),
  copyFile('index.html',outdir+'/index.html'),
  copyFile('assets/open-player.png',outdir+'/open-player.png'),
  build({
    entryPoints:{app:'src/app.tsx'},outdir,bundle:true,jsx:'automatic',loader:{'.gif':'binary'},
    minify:true,legalComments:'eof',target:'es2020',
    define:{'process.env.NODE_ENV':'"production"'},
    banner:{css:':root{'+vars+'}'}
  })
])
if(process.argv.includes('--android')){
  const {androidInterface}=await import('./compat/build.mjs')
  await androidInterface(vars,cascade)
}
const notices = []
for (const pkg of ['react','react-dom','scheduler']) {
  notices.push(pkg+'\n'+await readFile('node_modules/'+pkg+'/LICENSE','utf8'))
}
const notice = file=>readFile('../licenses/'+file,'utf8')
const entries=[
  ['Open Player',await readFile('../LICENSE','utf8')+'\n\n'+await readFile('../NOTICE.md','utf8')],
  ['Interface',notices.join('\n')+'\n'+await notice('pico-MIT.txt')],
  ['Playback',(await Promise.all(['mpv-Copyright.txt','Android-decoder-NOTICE.txt','Android-decoder-build.txt','Android-7-decoder-build.txt'].map(notice))).join('\n\n')],
  ['LGPL',await notice('LGPL-2.1.txt')],
  ['Apache',await notice('Apache-2.0.txt')],
  ['Rust',await notice('Rust.txt')]
]
// Load lengthy legal notices only when their panel opens. They are bundled
// data, escaped as a JSON value, with no dynamic paths or external requests.
const payload=JSON.stringify({licences:entries}).replaceAll('<','\\u003c')
await writeFile(outdir+'/licences.js','window.playerEvent('+payload+')')
// Android packages the lazy panel above. Keep the standalone Windows copy outside its assets.
await mkdir('../dist',{recursive:true})
await rm(outdir+'/LICENSES.txt',{force:true})
await rm(outdir+'/coast.jpg',{force:true})
await writeFile('../dist/LICENSES.txt',entries.map(([heading,body])=>heading+'\n\n'+body).join('\n\n'))
for (const asset of ['app.js','app.css','focus.js']) {
  const data = await readFile(outdir+'/'+asset)
  console.log(asset, data.length,'bytes',createHash('sha256').update(data).digest('hex').slice(0,12))
}
