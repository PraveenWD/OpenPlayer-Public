import {useLayoutEffect,useRef,useState,type PointerEvent} from 'react'
import {EpisodeCard,SeasonTabs} from './library'
import {Tool} from './icons'
import {motionScale,reduceMotion,smoothMotion,usePopupAnchor} from './motion'
import {play,type Details,type Video} from './native'

type Props={
  videos:Video[]
  current:Video
  data?:Details|null
  close:()=>void
}

export function dismissEpisodes(done:()=>void){
  const sheet=document.querySelector<HTMLElement>('.episode-shade')
  if(!sheet||reduceMotion()||!sheet.animate){done();return}
  if(sheet.dataset.closing)return
  sheet.dataset.closing='true'
  const fade=sheet.animate([{opacity:1},{opacity:0,transform:'translateY(12px)'}],
    {duration:190*motionScale(),easing:smoothMotion()?'cubic-bezier(.32,0,.65,1)':'ease-out',fill:'forwards'})
  fade.onfinish=fade.oncancel=done
}

export function EpisodePicker({videos,current,data,close}:Props){
  const picker=useRef<HTMLElement>(null)
  usePopupAnchor(picker,'Episodes',true)
  const [season,change]=useState(current.season)
  const seasons=Array.from(new Set(videos.map(v=>v.season))).filter(n=>n!=null)
  const selected=videos.filter(v=>v.season===season)
  const [edges,setEdges]=useState({prev:false,next:false})
  const strip=useRef<HTMLDivElement>(null)
  const direction=useRef(0)
  const drag=useRef<{id:number;x:number;y:number;left:number}|null>(null)
  const moved=useRef(false)
  function update(){
    const rail=strip.current
    if(!rail)return
    const prev=rail.scrollLeft>2,next=rail.scrollLeft+rail.clientWidth<rail.scrollWidth-2
    setEdges(old=>old.prev===prev&&old.next===next?old:{prev,next})
  }
  // Open on the current episode even if it is deep into a long season.
  // Keep focus on the season tab when the viewer deliberately changes it.
  useLayoutEffect(()=>{
    const rail=strip.current!
    const active=rail.querySelector<HTMLElement>('[aria-current=true]')
    const target=active||rail.querySelector<HTMLElement>('.episode')
    if(target){
      rail.scrollTo({left:active?target.offsetLeft+(target.offsetWidth-rail.clientWidth)/2:0,behavior:'instant'})
      if(!direction.current)target.focus({preventScroll:true})
    }
    drag.current=null
    moved.current=false
    const size=new ResizeObserver(update)
    size.observe(rail)
    update()
    return ()=>size.disconnect()
  },[season,current.id,selected.length])

  function step(rail:HTMLDivElement){
    const first=rail.children[0] as HTMLElement|undefined
    const second=rail.children[1] as HTMLElement|undefined
    return first&&second?second.offsetLeft-first.offsetLeft:rail.clientWidth
  }
  function move(sign:number){
    const rail=strip.current!
    const one=Math.max(1,step(rail))
    const count=Math.max(1,Math.floor(rail.clientWidth/one)-1)
    rail.scrollBy({left:sign*one*count,behavior:reduceMotion()?'instant':'smooth'})
  }
  function start(e:PointerEvent<HTMLDivElement>){
    moved.current=false
    if(e.pointerType==='touch'||!e.isPrimary||e.button!==0)return
    drag.current={id:e.pointerId,x:e.clientX,y:e.clientY,left:e.currentTarget.scrollLeft}
  }
  function slide(e:PointerEvent<HTMLDivElement>){
    const down=drag.current
    if(!down||down.id!==e.pointerId)return
    const rail=e.currentTarget,dx=down.x-e.clientX
    if(!moved.current){
      if(Math.abs(dx)<6||Math.abs(dx)<Math.abs(e.clientY-down.y))return
      moved.current=true
      rail.dataset.dragging='true'
      rail.setPointerCapture(e.pointerId)
    }
    rail.scrollLeft=down.left+dx
  }
  function release(e:PointerEvent<HTMLDivElement>){
    const down=drag.current
    if(!down||down.id!==e.pointerId)return
    if(e.type==='lostpointercapture'&&e.target!==e.currentTarget)return
    drag.current=null
    const rail=e.currentTarget
    delete rail.dataset.dragging
    if(!moved.current||e.type!=='pointerup')return
    const dx=down.x-e.clientX
    const one=step(rail)
    const amount=Math.abs(dx)<Math.min(36,one*.13)?0:Math.sign(dx)*Math.max(1,Math.round(Math.abs(dx)/one))
    rail.scrollTo({left:down.left+amount*one,behavior:reduceMotion()?'instant':'smooth'})
  }
  function choose(video:Video){
    close()
    if(video.id!==current.id)play(video)
  }
  return <div className="episode-shade" onClick={e=>{if(e.target===e.currentTarget)close()}}>
    <section ref={picker} className="episode-picker" role="dialog" aria-modal="true" aria-label="Episodes">
      <div className="episode-header">
        <h2>Episodes</h2>
        {seasons.length>0&&<SeasonTabs values={seasons} season={season} select={next=>{
          if(next===season)return
          direction.current=next>(season??0)?1:-1
          change(next)
        }}/>}
        <Tool name="close" label="Close Episodes" click={close}/>
      </div>
      <div className="rail-track">
        <div className="episode-list" key={season} ref={strip} data-incoming={direction.current}
          onScroll={update} onPointerDown={start} onPointerMove={slide} onPointerUp={release}
          onPointerCancel={release} onLostPointerCapture={release}
          onClickCapture={e=>{if(moved.current&&e.detail){e.preventDefault();e.stopPropagation()}}}
          onWheel={e=>{
            if(Math.abs(e.deltaY)<=Math.abs(e.deltaX)||e.ctrlKey)return
            e.currentTarget.scrollBy({left:e.deltaY*(e.deltaMode===1?24:1),behavior:'instant'})
          }}
          onFocus={e=>{
            const card=e.target.closest('.episode')
            if(card){
              e.currentTarget.querySelector('[data-recent]')?.removeAttribute('data-recent')
              card.setAttribute('data-recent','')
            }
          }}>
          {selected.map(v=><EpisodeCard key={v.id} video={v} data={data} current={v.id===current.id}
            eager={v.id===current.id} choose={choose}/>)}
        </div>
        {edges.prev&&<Tool name="back" style="rail-arrow prev" label="Previous episodes" click={()=>move(-1)}/>}
        {edges.next&&<Tool name="right" style="rail-arrow next" label="More episodes" click={()=>move(1)}/>}
      </div>
    </section>
  </div>
}
