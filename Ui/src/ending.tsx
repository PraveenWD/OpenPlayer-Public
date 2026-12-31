import {useLayoutEffect,useRef} from 'react'
import {Icon} from './icons'
import {Art} from './library'
import {code,inProgress,play,send,useHost,type Video} from './native'
import {autoFocusElement} from './navigation'

// Only a labelled chapter in the final stretch can shrink the picture
// automatically. For untagged files the ending stays full size until EOF.
export function inCredits(chapters:[number,string][]|undefined,time:number,duration:number){
  if(!chapters?.length||duration<=0)return false
  const index=chapters.findIndex(([at,label],i)=>
    at>=duration*.65&&time>=at&&time<(chapters[i+1]?.[0]??duration)&&
    /^(?:(?:(?:end(?:ing)?|closing|final)\s+)?credits|(?:end|closing|final)\s+titles|outro|முடிவு)$/i.test(label.trim()))
  return index>=0
}

function CreditsWindow({id,expand}:{id:number;expand:()=>void}){
  const frame=useRef<HTMLButtonElement>(null)
  useLayoutEffect(()=>{
    const element=frame.current!
    const fit=()=>{
      const box=element.getBoundingClientRect()
      if(!box.width||!box.height)return
      const rect=[box.x/innerWidth,box.y/innerHeight,box.width/innerWidth,box.height/innerHeight].map(v=>Math.round(v*10000))
      send('creditsWindow',{id,rect})
    }
    const resize=new ResizeObserver(fit)
    resize.observe(element)
    window.addEventListener('resize',fit)
    fit()
    return ()=>{
      window.removeEventListener('resize',fit)
      resize.disconnect()
      send('creditsWindow',{id,rect:null})
    }
  },[id])
  return <button ref={frame} className="credits-window" onClick={expand} aria-label="Watch credits">
    <span><Icon name="fullscreen" size={19}/>Watch credits</span>
  </button>
}

export function Ending({item,ended,expand}:{item:Video;ended:boolean;expand:()=>void}){
  const library=useHost('library')
  const own=library.rows.find(r=>r.entries.some(i=>library.items[i].id===item.id))
  // Preserve Continue Watching priority without offering a second season
  // of the same finished series or loading an unrelated network title.
  const choices=library.rows.filter(r=>r!==own).map(r=>library.items[r.current])
    .filter(v=>v&&v.id!==item.id&&!!v.audioOnly===!!item.audioOnly)
    .sort((a,b)=>Number(inProgress(b))-Number(inProgress(a))||Number(a.finished)-Number(b.finished)).slice(0,4)
  const first=own&&own.entries.length>1?library.items[own.entries[0]]:undefined
  useLayoutEffect(()=>autoFocusElement(ended?'[data-replay]':'.credits-window',true),[ended])
  return <main className={'player ending'+(ended?' ended':' credits')} aria-label={ended?'Finished':'Credits'}>
    {ended&&<div className="ending-art"><Art item={item} kind="hero"/></div>}
    <button className="ending-back" onClick={()=>send('stop')}><Icon name="back"/>Back</button>
    <div className="ending-title">
      <small>{code(item)}{ended?'  ·  Finished':''}</small>
      <h1>{item.title}</h1>
      <div className="ending-actions">
        {ended?<><button data-replay className="cta light" onClick={()=>play(item,'restart')}>
          <Icon name="play" size={19}/>{first?'Replay episode':'Play again'}</button>
          {first&&first.id!==item.id&&<button className="cta secondary" onClick={()=>play(first,'restart')}>Restart series</button>}</>:
          <button className="cta secondary" onClick={expand}><Icon name="fullscreen" size={19}/>Watch full screen</button>}
      </div>
    </div>
    {!ended&&<CreditsWindow id={item.id} expand={expand}/>}
    {choices.length>0&&<section className="ending-choices">
      <h2>{item.audioOnly?'More to listen to':'More to watch'}</h2>
      <div>{choices.map(v=><button key={v.id} aria-label={(inProgress(v)?'Resume ':'Play ')+v.title} onClick={()=>play(v)}>
        <span className="ending-still"><b aria-hidden="true">{v.title}</b><Art item={v} kind="card" eager/><span><Icon name="play" size={16}/></span></span>
        <strong>{v.title}</strong>
        {code(v)&&<small>{code(v)}</small>}
      </button>)}</div>
    </section>}
  </main>
}
