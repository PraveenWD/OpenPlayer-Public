import {useEffect,useRef,type ReactNode} from 'react'
import {preference} from './native'
import type {Focus} from './focus'

let loader:Promise<void>|undefined
function loadComposer() {
  if(!loader)loader=new Promise<void>(resolve=>{
    const script=document.createElement('script')
    script.src='./focus.js'
    const done=()=>{script.remove();resolve()}
    script.onload=done
    script.onerror=done
    document.head.append(script)
  })
  return loader
}

const clamp=(n:number,min:number,max:number)=>Math.min(max,Math.max(min,n))
function position(container:HTMLElement,img:HTMLImageElement,face:Focus|null){
  const width=container.clientWidth,height=container.clientHeight
  if(!height||!width||!img.naturalHeight)return
  const aspect=img.naturalWidth/img.naturalHeight
  // Aim the face above the rail and away from the title. The source stays
  // proportional, including portrait videos and scopes wider than 16:9.
  const h=height*(face?clamp(.34/face.size,.81,1.58):.93)
  const w=aspect*h
  const x=face?.x??.5
  const left=clamp(.739*width-x*w,Math.min(.49*width,width-w),Math.max(.49*width,width-w))
  const top=face?Math.min(0,.29*height-face.y*h):0
  const fade=Math.max(.01,Math.min(.165*width/w,x*.62))
  img.style.cssText='width:'+w+'px;height:'+h+'px;top:'+top+'px;left:'+left+'px;--fade:'+fade*100+'%'
}

function loaded(img:HTMLImageElement,signal:AbortSignal):Promise<boolean>{
  if(img.complete||signal.aborted)return Promise.resolve(img.naturalWidth>0)
  return new Promise(resolve=>{
    const end=()=>{
      signal.removeEventListener('abort',end)
      img.removeEventListener('error',end)
      img.removeEventListener('load',end)
      resolve(img.naturalWidth>0&&!signal.aborted)
    }
    signal.addEventListener('abort',end)
    img.addEventListener('load',end)
    img.addEventListener('error',end)
  })
}

export function SeriesArt({id,pinned,time,children}:{id:number;pinned?:number;time?:number;children?:ReactNode}){
  const canvas=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    const node=canvas.current!
    const frame=node.parentElement!
    const abort=new AbortController()
    const stopped=()=>abort.signal.aborted
    let current:HTMLImageElement|undefined
    let anchor:Focus|null=null
    const fit=()=>{if(current)position(node,current,anchor)}
    const resize=typeof ResizeObserver==='function'?new ResizeObserver(fit):undefined
    resize?.observe(node)
    window.addEventListener('resize',fit)
    const show=(img:HTMLImageElement,face:Focus|null)=>{
      if(stopped())return
      img.className='art character'
      img.alt=''
      img.draggable=false
      position(node,img,face)
      // Brief cross-fade when the wide fallback gives way to a portrait.
      // All images live in the backdrop, below the entire episode strip.
      if(current){
        const old=current
        const remove=()=>old.remove()
        old.style.opacity='0'
        setTimeout(remove,410)
      }
      node.appendChild(img)
      current=img
      anchor=face
      frame.dataset.framing=face?'portrait':'wide'
      requestAnimationFrame(()=>img.classList.add('loaded'))
    }
    const inspect=async(img:HTMLImageElement)=>{
      if(stopped())return null
      try {return await window.composeSeriesArt?.(img,stopped)??null}
      catch{return null}
    }
    const load=async(src:string)=>{
      const img=new Image()
      img.decoding='async'
      img.src=src
      return await loaded(img,abort.signal)?img:null
    }
    async function select(){
      const composer=loadComposer()
      const custom=pinned!=null?await load('./art/'+pinned+'/scene'):null
      if(stopped())return
      const hero=custom||await load('./art/'+id+'/hero')
      await composer
      if(stopped())return
      if(hero){
        const face=await inspect(hero)
        show(hero,face)
        if(custom||face||stopped())return
      }
      // Check one alternate composition from the same episode before
      // considering another card. A chosen frame always has priority.
      if(!stopped()&&window.composeSeriesArt){
        const alternate=await load('./art/'+id+'/portrait')
        const face=alternate&&await inspect(alternate)
        if(alternate&&face){show(alternate,face);return}
      }
      // Reuse only already-requested episode thumbnails. No library scan.
      const thumbnails=node.parentElement?.querySelectorAll<HTMLImageElement>('.episode-frame img')
      if(!thumbnails)return
      let candidate:{img:HTMLImageElement;face:Focus}|undefined
      for(const img of Array.from(thumbnails).slice(0,preference('low')==='On'?1:3)){
        if(stopped())return
        if(!await loaded(img,abort.signal))continue
        const face=await inspect(img)
        if(face&&(!candidate||face.score>candidate.face.score))candidate={img,face}
        else if(!current&&!stopped())show(img.cloneNode() as HTMLImageElement,null)
      }
      if(!candidate||stopped())return
      // The OS card can be a different moment from the full-size still.
      // Recheck the crop before substituting a higher resolution image.
      const candidateId=Number(candidate.img.closest<HTMLElement>('[data-episode]')?.dataset.episode)
      if(candidateId>0&&candidateId!==id&&preference('low')!=='On'){
        const higher=await load('./art/'+candidateId+'/hero')
        const face=higher&&await inspect(higher)
        if(higher&&face){show(higher,face);return}
      }
      if(!stopped()){
        // Loaded, decoded pixels do not travel through the native bridge.
        // A cloned image may still need a fresh resource on no-store hosts.
        const card=candidate.img.cloneNode() as HTMLImageElement
        card.loading='eager'
        if(await loaded(card,abort.signal))show(card,candidate.face)
      }
    }
    select().catch(()=>{ /* Artwork is optional, playback stays available. */ }).finally(()=>{if(!stopped())frame.dataset.ready='true'})
    return ()=>{
      abort.abort()
      resize?.disconnect()
      window.removeEventListener('resize',fit)
      node.replaceChildren()
      delete frame.dataset.ready
      delete frame.dataset.framing
    }
  },[id,pinned,time])
  return <div className="series-art" aria-hidden="true"><div className="scene-layer" ref={canvas}/>{children}</div>
}
