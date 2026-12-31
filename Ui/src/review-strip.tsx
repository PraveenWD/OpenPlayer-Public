import {useEffect,useLayoutEffect,useRef,useState,type PointerEvent} from 'react'
import {Icon} from './icons'
import {reduceMotion} from './motion'
import {send,type ServerMedia} from './native'

export function fileSize(n:number){
  const scale=n>=1e9?1e9:n>=1e6?1e6:1e3
  const unit=scale===1e9?'GB':scale===1e6?'MB':'KB'
  return n>0?(n/scale).toLocaleString(undefined,{maximumFractionDigits:1})+' '+unit:''
}

type Drag={pointer:number;x:number;y:number;tile:HTMLElement;left:number;axis?:'x'|'y'}

// Only the host can request a still, by the token of a pending handle.
// After confirmation or dismissal the native grant ceases to exist.
export function ReviewFrame({file,overlay=false}:{file:ServerMedia;overlay?:boolean}){
  const [available,show]=useState(false)
  const image=useRef<HTMLImageElement>(null)
  useEffect(()=>{
    const img=image.current
    if(!img||!file.reviewId||file.audioOnly)return
    const load=()=>{img.src='./review/'+file.reviewId}
    if(typeof IntersectionObserver==='undefined'){load();return}
    const observer=new IntersectionObserver(entries=>{
      if(entries[0]?.isIntersecting){observer.disconnect();load()}
    },{root:img.closest('.review-track'),rootMargin:'0px 140px'})
    observer.observe(img)
    return ()=>observer.disconnect()
  },[file.audioOnly,file.reviewId])
  return <span className="review-frame">
    {!available&&!overlay&&<Icon name={file.audioOnly?'audio':'episodes'} size={30}/>}
    {!file.audioOnly&&file.reviewId&&<img ref={image} alt="" draggable={false}
      decoding="async" onLoad={()=>show(true)} data-loaded={available||undefined}/>}
  </span>
}

export function ReviewStrip({items}:{items:ServerMedia[]}){
  const strip=useRef<HTMLDivElement>(null)
  const drag=useRef<Drag|null>(null)
  const blocked=useRef(false)
  const restore=useRef(-1)
  const [edges,setEdges]=useState({prev:false,next:false})
  function update(){
    const track=strip.current!
    const prev=track.scrollLeft>2,next=track.scrollWidth-track.clientWidth-track.scrollLeft>2
    setEdges(before=>before.prev===prev&&before.next===next?before:{prev,next})
  }
  useLayoutEffect(()=>{
    const track=strip.current!
    const wide=track.closest('.panel')
    wide?.classList.add('reviewing')
    const resize=new ResizeObserver(update)
    resize.observe(track)
    update()
    return ()=>{resize.disconnect();wide?.classList.remove('reviewing')}
  },[])
  useLayoutEffect(()=>{
    update()
    if(restore.current<0)return
    const track=strip.current!
    const tile=track.children[Math.min(items.length-1,restore.current)]
    restore.current=-1
    if(document.body.dataset.remote==='true'){
      const button=tile?.querySelector<HTMLElement>('.review-select:not(:disabled),.review-remove')
      button?.focus({preventScroll:true})
      tile?.scrollIntoView({block:'nearest',inline:'nearest'})
    }
  },[items.length])
  function step(direction:number){
    const track=strip.current!
    const space=(track.children[1] as HTMLElement)?.offsetLeft-(track.children[0] as HTMLElement).offsetLeft
    if(space>0)track.scrollBy({left:direction*space,behavior:reduceMotion()?'instant':'smooth'})
  }
  function edit(file:ServerMedia,only:boolean){
    if(!file.reviewId)return
    restore.current=items.indexOf(file)
    send(only?'serverOnly':'serverExclude',{id:file.reviewId})
  }
  function press(e:PointerEvent<HTMLElement>){
    if(e.button!==0||!e.isPrimary)return
    blocked.current=false
    if((e.target as HTMLElement).closest('.review-remove'))return
    drag.current={pointer:e.pointerId,x:e.clientX,y:e.clientY,tile:e.currentTarget,left:strip.current!.scrollLeft}
  }
  function move(e:PointerEvent<HTMLElement>){
    const state=drag.current
    if(!state||e.pointerId!==state.pointer)return
    const track=strip.current!,dx=e.clientX-state.x,dy=e.clientY-state.y
    if(!state.axis){
      if(Math.max(Math.abs(dx),Math.abs(dy))<8)return
      blocked.current=true
      state.axis=Math.abs(dx)>Math.abs(dy)?'x':'y'
      if(state.axis==='x'&&e.pointerType==='touch')return
      state.tile.setPointerCapture(e.pointerId)
      track.dataset.dragging=state.axis
    }
    if(state.axis==='x'){
      if(e.pointerType!=='touch')track.scrollLeft=state.left-dx
    }else{
      const amount=Math.max(-88,Math.min(0,dy))
      if(!reduceMotion())state.tile.style.transform='translateY('+amount*.54+'px)'
      state.tile.style.opacity=String(1+amount/120)
    }
  }
  function release(e:PointerEvent<HTMLElement>,file:ServerMedia){
    const state=drag.current
    if(!state||state.pointer!==e.pointerId)return
    // Transferring a touch from its button to the tile also sends a
    // bubbling lostpointercapture from that button. The swipe is still live.
    if(e.type==='lostpointercapture'&&e.target!==e.currentTarget)return
    drag.current=null
    delete strip.current!.dataset.dragging
    state.tile.style.removeProperty('transform')
    state.tile.style.removeProperty('opacity')
    if(e.type==='pointerup'&&state.axis==='y'&&state.y-e.clientY>52)edit(file,false)
  }
  return <div className="review-shelf">
    <div ref={strip} className="review-track" role="group" aria-label="Files to share"
      onScroll={update} onPointerMove={move}
      onClickCapture={e=>{if(blocked.current&&e.detail){e.preventDefault();e.stopPropagation()}}}>
      {items.map(file=><article key={file.reviewId??file.id} data-review={file.reviewId}
        onPointerDown={press} onPointerUp={e=>release(e,file)} onPointerCancel={e=>release(e,file)}
        onLostPointerCapture={e=>release(e,file)}>
        <button className="review-select" aria-label={'Only share '+file.title}
          aria-disabled={items.length===1||!file.reviewId}
          onClick={()=>{if(items.length>1)edit(file,true)}}>
          <ReviewFrame file={file}/>
          <strong dir="auto">{file.title}</strong>
          <small>{[fileSize(file.bytes),items.length>1?'Only this file':'Selected'].filter(Boolean).join(' · ')}</small>
        </button>
        {!!file.reviewId&&<button className="review-remove" aria-label={'Exclude '+file.title}
          onClick={()=>edit(file,false)}><Icon name="close" size={18}/></button>}
      </article>)}
    </div>
    {edges.prev&&<button className="review-prev" aria-label="Previous files" onClick={()=>step(-1)}><Icon name="back" size={18}/></button>}
    {edges.next&&<button className="review-next" aria-label="More files" onClick={()=>step(1)}><Icon name="right" size={18}/></button>}
  </div>
}
