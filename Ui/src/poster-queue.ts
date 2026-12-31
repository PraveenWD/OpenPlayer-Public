// Only visible, opted-in titles are submitted to the native lookup queue.
// Send catalogue IDs, never raw file names, search text, paths or URLs.
import {needsCategory,preference,send} from './native'
import {knownTitle} from './posters'

const visible=new Map<Element,number>()
const tried=new Map<number,{when:number;retry:boolean}>()
const ids=new WeakMap<Element,number>()
const retryAfter=12000
let pending=0,watcher:IntersectionObserver|undefined,browsing=false

function ready(){
  return browsing&&visible.size>0&&preference('online')==='On'&&navigator.onLine&&!document.hidden
}
let deadline=Infinity
function refresh(delay=120){
  // Continuous intersection changes must not starve a visible batch.
  const enabled=ready()
  if(enabled&&pending&&deadline<=performance.now()+delay)return
  window.clearTimeout(pending)
  deadline=performance.now()+delay
  pending=enabled?window.setTimeout(submit,delay):0
}
function submit(){
  pending=0
  if(!ready())return
  const now=performance.now()
  const count=preference('low')==='On'?4:16
  const fresh:number[]=[],retry:number[]=[]
  let next=Infinity
  for(const id of new Set(visible.values())){
    if(knownTitle(id)&&!needsCategory(id)){tried.delete(id);continue}
    const attempt=tried.get(id)
    if(!attempt||now-attempt.when>90000)fresh.push(id)
    else if(!attempt.retry){
      const due=attempt.when+retryAfter-now
      if(due<=0)retry.push(id)
      else next=Math.min(next,due)
    }
  }
  // Native queues are bounded. Retry one unacknowledged batch after the
  // initial scroll has settled. An unresolved name must not poll forever.
  const batch=fresh.concat(retry).slice(0,count)
  if(batch.length){
    for(const id of batch){
      const again=retry.includes(id)
      tried.delete(id)
      tried.set(id,{when:now,retry:again})
      if(!again)next=Math.min(next,retryAfter)
    }
    while(tried.size>192)tried.delete(tried.keys().next().value!)
    send('posterBatch',{ids:batch})
    if(fresh.length+retry.length>count)next=Math.min(next,3000)
  }
  if(Number.isFinite(next))refresh(Math.max(50,next))
}
export function resumePosterQueue(){
  tried.clear()
  refresh()
}
function visibility(){
  if(document.hidden)refresh()
  else resumePosterQueue()
}
export function setPosterBrowsing(enabled:boolean,playing:boolean){
  browsing=enabled
  // A full video releases all pending native artwork requests. Let only
  // still-unmatched cards ask again when returning from playback.
  if(playing||preference('online')!=='On')tried.clear()
  refresh()
}
export function observePoster(card:HTMLElement,id:number,matched:boolean,manual?:string){
  if(matched&&!needsCategory(id)){tried.delete(id);return}
  // A previous automatic miss must not delay a newly supplied IMDb ID.
  if(manual)tried.delete(id)
  if(!('IntersectionObserver'in window)||id<=0||id===2147483647)return
  if(!watcher){
    watcher=new IntersectionObserver(entries=>{
      for(const entry of entries){
        const id=ids.get(entry.target)
        if(id&&entry.isIntersecting)visible.set(entry.target,id)
        else visible.delete(entry.target)
      }
      refresh()
    },{rootMargin:'120px 40px'})
    window.addEventListener('online',resumePosterQueue)
    window.addEventListener('offline',visibility)
    document.addEventListener('visibilitychange',visibility)
  }
  ids.set(card,id)
  watcher.observe(card)
  return ()=>{
    watcher?.unobserve(card);ids.delete(card);visible.delete(card)
    if(!visible.size){window.clearTimeout(pending);pending=0}
  }
}
