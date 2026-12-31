// Update after a dependency change. Uses the same registry packages as Cargo.
import {execFileSync} from 'node:child_process'
import {createHash} from 'node:crypto'
import {readFileSync,readdirSync,writeFileSync} from 'node:fs'
import {dirname,join} from 'node:path'
import {fileURLToPath} from 'node:url'

const root=fileURLToPath(new URL('../',import.meta.url))
const index=new Map(), texts=new Map()
for(const platform of ['x86_64-pc-windows-msvc','aarch64-linux-android','armv7-linux-androideabi','x86_64-linux-android']){
  const raw=execFileSync('cargo',['metadata','--format-version','1','--offline','--locked','--filter-platform',platform],
    {cwd:root,maxBuffer:64*1024*1024,encoding:'utf8'})
  const {packages,resolve}=JSON.parse(raw)
  const nodes=new Map(resolve.nodes.map(n=>[n.id,n]))
  const crates=new Map(packages.map(p=>[p.id,p]))
  const seen=new Set()
  const visit=id=>{
    if(seen.has(id))return
    seen.add(id)
    const pkg=crates.get(id)
    // A proc-macro can also ship tests and examples. Those targets do not
    // turn it into a runtime dependency.
    if(!pkg.targets.some(t=>t.kind.some(kind=>['lib','rlib','dylib','cdylib','staticlib'].includes(kind))))return
    if(id!==resolve.root)index.set(pkg.name+' '+pkg.version,pkg)
    for(const dep of nodes.get(id).deps)if(dep.dep_kinds.some(k=>k.kind===null))visit(dep.pkg)
  }
  visit(resolve.root)
}
const references=[],missing=[]
for(const key of [...index.keys()].sort()){
  const pkg=index.get(key)
  const dir=dirname(pkg.manifest_path)
  const files=readdirSync(dir,{withFileTypes:true}).filter(f=>f.isFile()&&/^(licen[cs]e|copying|copyright|unlicen[cs]e|notice)([._-]|$)/i.test(f.name))
    .map(f=>join(dir,f.name)).sort()
  if(!files.length&&pkg.name.startsWith('webview2-com'))files.push(join(root,'licenses/WebView2-Rust.txt'))
  if(!files.length){missing.push(key);continue}
  const refs=new Set()
  for(const file of files){
    const contents=readFileSync(file,'utf8').replaceAll('\r\n','\n').replace(/[ \t]+$/gm,'').trim()
    if(contents.includes('\x00')||!contents)throw new Error('Inspect license file for '+key)
    const hash=createHash('sha256').update(contents).digest('hex')
    if(!texts.has(hash))texts.set(hash,{number:texts.size+1,contents})
    refs.add(texts.get(hash).number)
  }
  references.push(key+'  |  '+(pkg.license||'See text')+'  |  '+[...refs].map(i=>'['+i+']').join(', '))
}
if(missing.length)throw new Error('Provide missing notices for '+missing.join(', '))
let body='Rust dependencies for Windows and Android\n\n'
body+=references.join('\n')+'\n'
for(const {number,contents} of texts.values())body+='\n\n['+number+']\n'+contents+'\n'
const output=join(root,'licenses/Rust.txt')
if(process.argv.includes('--check')){
  if(body!==readFileSync(output,'utf8').replaceAll('\r\n','\n'))throw new Error('Run node scripts/rust-notices.mjs')
}else writeFileSync(output,body)
console.log(references.length+' packages, '+texts.size+' distinct notices')
