import {LoadingRing} from './loading'
import {useEffect,useState} from 'react'
import {clock,send,useHost,type Playback} from './native'
import {Icon} from './icons'

const precise=(t:number)=>clock(t)+'.'+String(Math.floor(t%1000)).padStart(3,'0')

export function PlaybackTools({status,start,mark,close}:{status:Playback;start?:number;mark:(v?:number)=>void;close:()=>void}){
  const {id,duration,repeatRange:range}=status
  const time=Math.max(0,Math.min(duration-1,Math.round(status.time)))
  const marks=useHost('marks')
  const list=marks?.id===id?marks.times:[]
  const [fine,adjust]=useState<number>()
  const [pending,wait]=useState<number>()
  const [failed,fail]=useState(false)
  useEffect(()=>{send('marks',{id})},[id])
  useEffect(()=>{if(range)mark(undefined)},[range?.[0],range?.[1]])
  useEffect(()=>{
    if(pending==null)return
    if(marks?.id===id&&marks.times.includes(pending)){wait(undefined);return}
    const timer=window.setTimeout(()=>{wait(undefined);fail(true)},5000)
    return ()=>window.clearTimeout(timer)
  },[id,marks,pending])
  const at=fine??time
  const has=list.includes(at)
  const canEnd=start!=null&&at-start>=500
  function jump(to:number){
    if(range&&(to<range[0]||to>=range[1]))send('repeatRange',{id})
    send('seek',{value:to})
    close()
  }
  function bookmark(){
    fail(false);wait(at)
    send('marks',{id,position:at,keep:true})
  }
  return <div className="playback-tools">
    <div className="mark-position">
      <strong>{precise(at)}</strong>
      {fine==null?<button onClick={()=>adjust(at)}>Adjust</button>:<button onClick={()=>adjust(undefined)}>Use current time</button>}
    </div>
    {fine!=null&&<div className="mark-step">
      {[-1000,-50,50,1000].map(value=><button key={value} onClick={()=>adjust(Math.max(0,Math.min(duration-1,fine+value)))}>
        {value>0?'+':'−'}{Math.abs(value)===1000?'1 s':'50 ms'}</button>)}
    </div>}
    <button className="choice" data-primary disabled={has||pending!=null||list.length>=256} onClick={bookmark}>
      {pending!=null?'Saving…':has?'Bookmarked':list.length>=256?'Bookmark limit reached':'Add bookmark'}{pending!=null?<LoadingRing/>:<Icon name={has?'check':'add'} size={19}/>}</button>
    {failed&&<p role="alert">Could not confirm the bookmark. Try again.</p>}
    <h3>A–B repeat</h3>
    {range?<><p>{precise(range[0])} – {precise(range[1])}</p>
      <button className="choice" onClick={()=>{send('repeatRange',{id});mark(undefined)}}>Stop repeating</button></>:
      start==null?<button className="choice" disabled={duration-at<500} onClick={()=>{mark(at);adjust(undefined)}}>Mark start</button>:
      <><p>From {precise(start)} · Choose an end at least half a second later.</p>
        <div className="mark-step">
          <button onClick={()=>mark(undefined)}>Cancel</button>
          <button disabled={!canEnd} onClick={()=>{send('repeatRange',{id,start,end:at});adjust(undefined)}}>Mark end</button>
        </div>
      </>}
    {!!list.length&&<><h3>Bookmarks</h3>{list.map(position=><div key={position} className="mark-actions">
      <button disabled={position>=duration} onClick={()=>jump(position)}><Icon name="play" size={16}/>{precise(position)}</button>
      <button aria-label={'Remove bookmark at '+precise(position)} onClick={()=>send('marks',{id,position,keep:false})}><Icon name="close" size={18}/></button>
    </div>)}</>}
  </div>
}
