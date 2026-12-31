import {useState} from 'react'
import {clock} from './native'

// Only a named chapter with a known following boundary is skippable.
// Ordinary scenes, chapters with no end and unmarked files stay untouched.
export function chapterSkip(chapters:[number,string][]|undefined, time:number, end:number){
  if(!chapters||time<0||time>=end)return
  for(let i=0;i+1<chapters.length;i++){
    const [start,title]=chapters[i]
    const next=chapters[i+1][0]
    if(start<0||time<start||time>=next||next>=end||next-start>300000)continue
    const name=title.trim().toLocaleLowerCase().replace(/[ _-]+/g,' ')
    if(/^(intro|opening credits|opening theme|title sequence|opening titles|op|தொடக்கப் பாடல்)$/.test(name))return {name:'Skip Intro',at:next}
    if(/^(recap|previously on|previous episode recap|முந்தைய கதை)$/.test(name))return {name:'Skip Recap',at:next}
  }
}

function target(text:string, duration:number) {
  const parts=text.trim().split(':')
  if(!parts.length||parts.length>3||!parts.every((v,i)=>i===0?/^\d{1,7}$/.test(v):/^[0-5]?\d$/.test(v)))return
  const ms=parts.reduce((time,part)=>time*60+Number(part),0)*1000
  return ms<duration?ms:undefined
}

export function JumpToTime({now,duration,choose}:{now:number;duration:number;choose:(at:number)=>void}){
  const [text,change]=useState(()=>clock(now))
  const at=target(text,duration)
  return <form className="jump-time" onSubmit={event=>{event.preventDefault();if(at!==undefined)choose(at)}}>
    <label>Time
      <input autoFocus data-primary type="text" inputMode="text" spellCheck={false} aria-invalid={at===undefined}
        maxLength={13} value={text} onFocus={e=>e.currentTarget.select()} onChange={e=>change(e.target.value)} aria-describedby="time-help"/>
    </label>
    <p id="time-help">{at===undefined?'Choose a time before '+clock(duration)+'.':'Use seconds, minutes:seconds or hours:minutes:seconds.'}</p>
    <button className="cta light" disabled={at===undefined} type="submit">Go to {at===undefined?'time':clock(at)}</button>
  </form>
}
