// Only compressed artwork is retained. No WebView disk cache or remote URLs.
// A title on three shelves shares one request, including during navigation.
type Priority='high'|'auto'|'low'
const pool=new Map<string,Blob>()
// An image URL is also a WebView decode cache key. Share it across rows,
// tabs and Back until both its cache entry and its last mounted use are gone.
type Resource={url:string;users:number;retained:boolean}
const resources=new WeakMap<Blob,Resource>()
// Mounted cards already own their blob. Reuse it even when a long scroll
// pushes its entry out of the bounded cache. The last unmount releases it.
const mounted=new Map<string,Blob>()
function release(path:string,blob:Blob,eviction=false){
  const asset=resources.get(blob)
  if(!asset)return
  if(eviction)asset.retained=false
  else asset.users--
  if(!asset.users&&mounted.get(path)===blob)mounted.delete(path)
  if(asset.users===0&&!asset.retained){
    URL.revokeObjectURL(asset.url)
    resources.delete(blob)
  }
}
function acquire(blob:Blob,retained:boolean){
  let asset=resources.get(blob)
  if(!asset){
    asset={url:URL.createObjectURL(blob),users:0,retained}
    resources.set(blob,asset)
  }
  asset.users++
  return asset.url
}
const pending=new Map<string,Promise<Blob|null>>()
const live=new Map<number,string>()
// Native hosts allow requests for only the currently matched title. A hover
// may end before bytes arrive. Wait for that title to be authorised again
// rather than polling in the background or dropping other loaded cards.
const retryOnFocus=new Map<number,Set<()=>void>>()
// A newly added sidecar or a reconnected drive can fill an earlier miss.
// Keep only mounted misses and retry once per explicit library refresh.
const missingLocal=new Map<HTMLImageElement,()=>void>()
export function retryMissingArtwork(){
  for(const [img,retry] of missingLocal){
    if(!img.isConnected||!img.hidden||img.closest('[inert]')||
      img.parentElement?.querySelector('.art.loaded:not([hidden])'))continue
    missingLocal.delete(img)
    retry()
  }
}
let used=0,light=false
const remote='./matched/'
const allowed=/^\.\/(art|matched)\/[1-9]\d*\/(hero|portrait|card|logo|poster|backdrop|face-\d)$/
function drop(key:string){
  const old=pool.get(key)
  if(old){used-=old.size;release(key,old,true)}
  pool.delete(key)
  pending.delete(key)
}
function trim(){
  while(pool.size>(light?14:60)||used>(light?3:12)*1024*1024)drop(pool.keys().next().value!)
}
export function constrainPosters(low:boolean){light=low;trim()}
export function forgetPosters(id?:number,onlineOnly=false){
  if(id)live.delete(id)
  else live.clear()
  for(const key of new Set([...pool.keys(),...pending.keys(),...mounted.keys()])){
    if(onlineOnly&&!key.startsWith(remote))continue
    if(!id||key.split('/')[2]===String(id)){mounted.delete(key);drop(key)}
  }
}
export function matchTitle(id:number,imdb:string,prefetch=true){
  if(!id||!/^tt\d{7,12}$/.test(imdb))return
  if(live.has(id)&&live.get(id)!==imdb)forgetPosters(id,true)
  live.delete(id)
  live.set(id,imdb)
  // IDs belong to library items. Prune them on removal, correction or
  // opt-out. Evicting one after 64 matches blanked unrelated visible cards.
  // Save the card before the focused backdrop moves back into a rail.
  const waiting=retryOnFocus.get(id)
  if(waiting){
    retryOnFocus.delete(id)
    for(const retry of waiting)retry()
  }
  if(prefetch&&!light&&!waiting&&!hit(remote+id+'/poster'))void read(remote+id+'/poster','low')
}
export function knownTitle(id:number){return live.get(id)}
function hit(path:string){
  const result=pool.get(path)
  if(result){pool.delete(path);pool.set(path,result)}
  return result||mounted.get(path)
}
function read(path:string,priority:Priority):Promise<Blob|null>{
  if(!allowed.test(path))return Promise.resolve(null)
  const cached=hit(path)
  if(cached)return Promise.resolve(cached)
  const inflight=pending.get(path)
  if(inflight)return inflight
  const request=fetch(path,{mode:'same-origin',credentials:'omit',redirect:'error',priority} as RequestInit)
    .then(r=>r.ok?r.blob():null)
    .then(blob=>{
      if(!blob||!blob.size||blob.size>8*1024*1024||!/^image\/(png|jpeg|webp)$/.test(blob.type))return null
      if(pending.get(path)!==request)return null
      pool.set(path,blob)
      used+=blob.size
      trim()
      return blob
    }).catch(()=>null).finally(()=>{if(pending.get(path)===request)pending.delete(path)})
  pending.set(path,request)
  return request
}
// Set up just the next banner while the current one is still on screen.
// Decode the same object URL used by the mounted image, never a second fetch.
const decoded=new WeakSet<Blob>()
// A valid Content-Type does not guarantee decodable bytes. A late error
// from an old card must never evict its corrected replacement.
function discardBroken(path:string,blob:Blob){
  if(mounted.get(path)===blob)mounted.delete(path)
  if(pool.get(path)===blob)drop(path)
}
export function readyPoster(path:string){
  const blob=pool.get(path)||mounted.get(path)
  return !!blob&&decoded.has(blob)
}
export async function preparePoster(path:string){
  if(!window.fetch||!URL.createObjectURL)return false
  const blob=await read(path,'high')
  if(!blob)return false
  if(decoded.has(blob))return true
  const image=new Image()
  image.decoding='async'
  try{
    image.src=acquire(blob,pool.get(path)===blob)
    if(typeof image.decode==='function')await image.decode()
    else if(!image.complete)await new Promise<void>((resolve,reject)=>{
      image.onload=()=>resolve()
      image.onerror=reject
    })
    if(!image.naturalWidth){discardBroken(path,blob);return false}
    if(hit(path)!==blob)return false
    decoded.add(blob)
    return true
  }catch{
    discardBroken(path,blob)
    return false
  }finally{
    release(path,blob)
  }
}
const starts=new WeakMap<Element,()=>void>()
let visible:IntersectionObserver|undefined
// Release this image's reference on unmount. A slow response can
// warm the cache, but it cannot paint a different card or overwrite a hit.
export function bindPoster(img:HTMLImageElement,path:string,priority:Priority,failed:()=>void){
  let active=true,owned:Blob|undefined,started=false,retried=false,timer=0
  const id=path.startsWith(remote)?Number(path.split('/')[2]):0
  function set(blob:Blob|null,ready=false){
    if(!active)return
    if(!blob){
      if(id){
        const waiting=retryOnFocus.get(id)||new Set<()=>void>()
        waiting.add(start)
        retryOnFocus.set(id,waiting)
        started=false
        // A busy native image queue may decline an already authorised
        // request. Retry once for a visible card without waiting for hover.
        const match=knownTitle(id)
        if(!retried&&match&&(path.endsWith('/poster')||path.endsWith('/backdrop'))){
          retried=true
          timer=window.setTimeout(()=>{
            if(!active||started||document.hidden||knownTitle(id)!==match||img.closest('[inert]'))return
            const card=img.closest('.poster,.title-stage,.hero')
            const bounds=card?.getBoundingClientRect()
            if(bounds&&bounds.right>0&&bounds.left<innerWidth&&bounds.bottom>0&&bounds.top<innerHeight)start()
          },2200)
        }
      }else if(/^\.\/art\/\d+\/(card|hero|portrait)$/.test(path)){
        started=false
        missingLocal.set(img,start)
      }
      failed()
      return
    }
    missingLocal.delete(img)
    window.clearTimeout(timer)
    const waiting=retryOnFocus.get(id)
    if(waiting?.delete(start)&&!waiting.size)retryOnFocus.delete(id)
    img.hidden=false
    owned=blob
    mounted.set(path,blob)
    const object=acquire(blob,pool.get(path)===blob)
    if(ready)img.classList.add('reused')
    if(decoded.has(blob))img.classList.add('loaded')
    if(img.src!==object)img.src=object
  }
  function start(){
    if(!active||started)return
    started=true
    const cached=hit(path)
    if(cached)set(cached,true)
    else if(!allowed.test(path)||!window.fetch||!URL.createObjectURL)img.src=path
    else void read(path,priority).then(blob=>set(blob))
  }
  function broken(){
    if(!active||!owned||resources.get(owned)?.url!==img.src)return
    discardBroken(path,owned)
    release(path,owned)
    owned=undefined
    img.classList.remove('loaded','reused')
    set(null)
  }
  img.addEventListener('error',broken)
  // Join a request started by a live title match synchronously. Waiting for
  // the observer here can miss a rejected request and start a duplicate.
  if(priority!=='low'||pending.has(path)||hit(path)||typeof IntersectionObserver==='undefined')start()
  else{
    visible??=new IntersectionObserver(entries=>{
      for(const entry of entries)if(entry.isIntersecting){
        visible!.unobserve(entry.target)
        starts.get(entry.target)?.()
        starts.delete(entry.target)
      }
    },{rootMargin:'180px 300px'})
    starts.set(img,start)
    visible.observe(img)
  }
  return ()=>{
    active=false
    img.removeEventListener('error',broken)
    missingLocal.delete(img)
    window.clearTimeout(timer)
    const waiting=retryOnFocus.get(id)
    if(waiting?.delete(start)&&!waiting.size)retryOnFocus.delete(id)
    visible?.unobserve(img)
    starts.delete(img)
    if(owned)release(path,owned)
  }
}


// Never start thumbnail extraction on the decoder's critical startup path.
export function cachedCover(id:number,portrait:boolean){
  const roots=[remote+id+'/','./art/'+id+'/']
  const choices=[roots[0]+(portrait?'poster':'backdrop'),roots[1]+(portrait?'portrait':'hero'),roots[0]+'poster',roots[1]+'card',roots[1]+(portrait?'hero':'portrait')]
  for(const path of choices){
    const blob=hit(path)
    if(blob)return blob
  }
}
