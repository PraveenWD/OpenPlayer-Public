import {type CSSProperties,useEffect,useRef,useState} from 'react'
import {clock,sampleCue,send} from './native'

export function RatePicker({value,close,setRate}:{value:number;close:()=>void;setRate:(value:number)=>void}){
  const [draft,preview]=useState<number|null>(null)
  const min=.25,max=3
  const rate=Math.max(min,Math.min(max,draft??value))
  const label=Number(rate.toFixed(2))+'×'
  function change(v:number){
    const next=Math.max(min,Math.min(max,Math.round(v*100)/100))
    preview(next)
    setRate(next)
  }
  useEffect(()=>{
    if(draft===null)return
    const wait=window.setTimeout(()=>preview(null),500)
    return ()=>window.clearTimeout(wait)
  },[draft])
  return <div className="rate-control">
    <output aria-hidden="true">{label}</output>
    <input type="range" min={min} max={max} step={.05} value={rate} data-primary aria-label="Custom playback speed"
      aria-valuetext={label} onChange={e=>change(e.target.valueAsNumber)}
      style={{'--amount':((rate-min)/(max-min)*100)+'%'} as CSSProperties}/>
    <div className="rate-stops">{[min,1,2,max].map(v=>
      <button type="button" aria-pressed={rate===v} key={v} onClick={()=>{change(v);close()}}>{v}×</button>)}</div>
  </div>
}

export function SleepTimer({id,seconds,close}:{id:number;seconds:number;close:()=>void}){
  const [minutes,edit]=useState('')
  const valid=/^\d{1,3}$/.test(minutes)&&Number(minutes)>0&&Number(minutes)<=180
  function apply(value:number){send('sleep',{value,id});close()}
  return <>
    <p aria-live="off">{seconds>0?clock(seconds*1000)+' remaining':'Off'} · Continues across episodes.</p>
    <div className="rate-presets">{[0,15,30,45,60,90].map(v=>
      <button className="choice" key={v} onClick={()=>apply(v)}>{v?v+' min':'Off'}</button>)}</div>
    <form className="custom-sleep" onSubmit={e=>{e.preventDefault();if(valid)apply(Number(minutes))}}>
      <input className="query" type="text" aria-label="Custom minutes" inputMode="numeric" autoComplete="off" placeholder="1–180 min"
        maxLength={3} value={minutes} onChange={e=>edit(e.target.value)}/>
      <button type="submit" disabled={!valid}>Set timer</button>
    </form>
  </>
}

export const syncOffset=(ms:number,limit=60000)=>Math.max(-limit,Math.min(limit,Math.round(ms)))
const offsetLabel=(ms:number)=>(ms>0?'+':'')+ms+' ms'
type Mark={at:number;epoch:number;first:boolean;rate:number;delay:number}
export function Sync({id,audio=false,value,playing,rate,limit=60000}:{id:number;audio?:boolean;value:number;playing:boolean;rate:number;limit?:number}) {
  const action=audio?'audioDelay':'delay'
  const [mark,set]=useState<Mark|null>(null)
  const [message,note]=useState('')
  const [measured,report]=useState<{target:number;limited:boolean}|null>(null)
  const cancel=useRef<()=>void>(()=>{})
  const [waiting,busy]=useState(false)
  const edits=useRef<{at:number;ms:number}|null>(null)
  function change(ms:number){
    cancel.current();busy(false)
    set(null);note('');report(null)
    const target=syncOffset(ms,limit)
    edits.current={at:performance.now(),ms:target}
    send(action,{value:target})
    return target
  }
  function step(delta:number){
    const last=edits.current
    change((last&&performance.now()-last.at<500?last.ms:value)+delta)
  }
  useEffect(()=>{
    busy(false)
    if(mark&&(!playing||mark.rate!==rate||value!==mark.delay)){
      set(null);note('Timing changed. Try again.')
    }
    return ()=>cancel.current()
  },[id,playing,rate,value,audio])
  // Only acknowledge a measured correction once the native player echoes it.
  useEffect(()=>{
    if(!measured||measured.target===value)return
    const timeout=window.setTimeout(()=>{
      report(null);note('Current sync is '+offsetLabel(value)+'.')
    },1500)
    return ()=>window.clearTimeout(timeout)
  },[measured,value])
  // Compare matching cues on the actual media clock, so buffering, pausing
  // and speed changes cannot be mistaken for an audio or subtitle delay.
  function cue(first:boolean){
    if(waiting||!playing)return
    busy(true);report(null);note('')
    cancel.current=sampleCue(id,point=>{
      busy(false)
      if(!point||mark&&point[1]!==mark.epoch){
        set(null);note('Timing changed. Try again.');return
      }
      const [at,epoch]=point
      if(!mark||mark.first===first){
        set({at,epoch,first,rate,delay:value});note('')
        return
      }
      const difference=at-mark.at
      if(difference<=0||difference>60000){
        set(null);note('Use two matching cues during playback.');return
      }
      // An early stream must be delayed by the elapsed media time.
      const wanted=mark.delay+(mark.first?difference:-difference)
      const target=change(wanted)
      report({target,limited:target!==wanted})
    })
  }
  return <div className="sync"><b>{audio?'Audio':'Subtitle'} sync &nbsp; {value>0?'+':''}{value} ms</b>
    <div><button disabled={value<=-limit} onClick={()=>step(-50)}>−50 ms</button><button onClick={()=>change(0)}>Reset</button>
    <button disabled={value>=limit} onClick={()=>step(50)}>+50 ms</button></div>
    <details className="sync-measure">
      <summary tabIndex={0}>Match two cues</summary>
      <p>{!playing?'Resume playback to measure.':mark?'Tap the matching cue when it happens.':
        audio?'Tap once when you hear a sound and once when you see its source, in either order.':
        'Tap once when you see a line and once when you hear it, in either order.'}</p>
      <div>
        <button disabled={!playing} aria-pressed={mark?.first===true} onClick={()=>cue(true)}>{audio?'Hear sound':'See text'}</button>
        <button disabled={!playing} aria-pressed={mark?.first===false} onClick={()=>cue(false)}>{audio?'See action':'Hear speech'}</button>
      </div>
      {(mark||waiting)&&<button className="sync-cancel" onClick={()=>{cancel.current();busy(false);set(null)}}>Cancel</button>}
      {measured&&value===measured.target&&<p role="status">
        {measured.limited?'Device limit reached. ':''}Applied {offsetLabel(value)}
      </p>}
      {!!message&&<p role="status">{message}</p>}
    </details>
  </div>
}
