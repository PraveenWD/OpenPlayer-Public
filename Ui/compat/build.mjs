// Android 7 can ship with Chromium 52. Only those WebViews need this second
// compilation. Both bundles use the same app, data contract and app-owned origin.
import {build,transform} from 'esbuild'
import {readFile,writeFile,mkdir} from 'node:fs/promises'

// Expand character properties in our search expressions at build time. Old
// V8 can parse Unicode ranges but cannot compile Unicode property escapes.
function ranges(category){
  const test=new RegExp('\\p{'+category+'}','u')
  let result=''
  const hex=n=>'\\u'+n.toString(16).padStart(4,'0')
  for(let n=0;n<=65535;n++){
    if(!test.test(String.fromCharCode(n)))continue
    const start=n
    while(n<65535&&test.test(String.fromCharCode(n+1)))n++
    result+=hex(start)+(start===n?'':'-'+hex(n))
  }
  return result
}

// Values containing var() can pass through esbuild with 4/8-digit hex
// colours intact. Chromium 52 rejects the whole declaration (including
// gradients and shadows) if even one of those colours is unsupported.
function legacyColors(css){
  return css.replace(/url\([^)]*\)|"[^"]*"|'[^']*'|([(:,\s])#([\da-f]{8}|[\da-f]{4})(?![\w-])/gi,(token,prefix,hex)=>{
    if(!hex)return token
    const pairs=hex.length===4?hex.replace(/./g,'$&$&'):hex
    const [r,g,b,a]=pairs.match(/../g).map(n=>parseInt(n,16))
    return prefix+'rgba('+[r,g,b,Number((a/255).toFixed(4))].join(',')+')'
  })
}

function cssFallback(css){
  const scales=new Map()
  const size=/^(-?(?:\d+\.?\d*|\.\d+))(px|rem|vw|vh|vmin|vmax)$/
  // Store viewport-based lengths as numeric tuples. Nothing from the user's
  // media or markup is interpreted as an expression.
  // Resolve env() before parsing max() for old WebViews. The compatibility
  // stylesheet restores the inset variables where env() is supported.
  css=css.replace(/\benv\(safe-area-inset-\w+(?:,\s*0px)?\)/g,'0px')
    .replace(/\bmax\((var\(--[\w-]+\))(?:,\s*0px)+\)/g,'$1')
    .replace(/\bmax\((\d+px),\s*var\(--safe-[tb]\)\)/g,'$1')
    .replace('max(38px,var(--tile))','var(--tile,38px)')
    .replaceAll('max(calc(0px + 16px),5.5vh)','max(16px,5.5vh)')
    .replaceAll('clamp(92px,calc((100vw - 2 * var(--start) - 5 * var(--gap)) / 6.8),420px)','clamp(92px,13.55vw,420px)')
    .replace('min(calc(100vw - 24px),18rem)','min(92vw,18rem)')
  for(let pass=0;pass<4;pass++){
    css=css.replace(/\b(min|max|clamp)\(([^()]+)\)/g,(all,kind,raw)=>{
      const args=raw.split(',').map(s=>s.trim())
      const units=args.map(x=>size.exec(x))
      if(units.some(x=>!x))return args[kind==='clamp'?1:0]
      if(!scales.has(all))scales.set(all,[kind,...units.map(x=>[Number(x[1]),x[2]])])
      return 'var(--v'+Array.from(scales.keys()).indexOf(all)+','+args[0]+')'
    })
  }
  // A clamp around an existing responsive length can keep the middle
  // value on WebViews without CSS comparison functions.
  css=css.replace(/\bclamp\([^,()]+,((?:calc|var)\((?:[^()]|\([^()]*\))*\)),[^,()]+\)/g,'$1')
    // Early Android WebViews ignore motion preference queries and selector
    // lists inside :not(). System motion is also enforced by useAppearance.
    .replace(/\(prefers-reduced-motion:\s*no-preference\)/g,'(min-width:0px)')
    .replace(/:not\((\[data-[\w-]+=[\w-]+\]),\s*(\[data-[\w-]+=[\w-]+\])\)/g,':not($1):not($2)')
    .replace(/:is\(/g,':-webkit-any(')
    .replace(/\b(padding|margin)-inline-(start|end):/g,(_,style,edge)=>style+'-'+(edge==='start'?'left':'right')+':')
    .replace(/([;{]\s*)(padding|margin)-inline:([^;}]+)/g,'$1$2-left:$3;$2-right:$3')
    .replace(/:focus-visible/g,':focus')
  return {css,scales:[...scales.values()]}
}

export async function androidInterface(vars,cascade){
  const outdir='build/compat'
  await mkdir(outdir,{recursive:true})
  const target='chrome52'
  const classes=new Map()
  const compat={name:'legacy-unicode',setup(build){
    build.onLoad({filter:/(genres|library-search)\.ts$/},async({path})=>{
      const source=await readFile(path,'utf8')
      const contents=source.replace(/\\p\{([LMNP])\}/g,(_,kind)=>{
        if(!classes.has(kind))classes.set(kind,ranges(kind))
        return classes.get(kind)
      })
      return {contents,loader:'ts'}
    })
  }}
  const app=await build({entryPoints:{app:'src/app.tsx'},outdir,bundle:true,jsx:'automatic',
    loader:{'.gif':'binary'},minify:true,legalComments:'eof',target,write:false,plugins:[compat],
    define:{'process.env.NODE_ENV':'"production"'},banner:{css:':root{'+vars+'}'}})
  const {css,scales}=cssFallback(app.outputFiles.find(f=>f.path.endsWith('.css')).text)
  const bootstrap=await transform(await readFile('compat/runtime.js','utf8'),
    {target,minify:true,define:{VIEWPORT_LENGTHS:JSON.stringify(scales)}})
  await Promise.all([
    writeFile(outdir+'/app.js',bootstrap.code+'\n'+app.outputFiles.find(f=>f.path.endsWith('.js')).text),
    writeFile(outdir+'/app.css',legacyColors(css)+'\n'+await readFile('compat/layout.css','utf8')),
    build({entryPoints:{focus:'src/focus.ts'},outdir,bundle:true,minify:true,target,
      define:{CASCADE:JSON.stringify(cascade.toString('base64'))}})
  ])
}
