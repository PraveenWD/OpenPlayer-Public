import {memo,useEffect,useRef,useState} from 'react'
import {Icon} from './icons'
import {send,useHost,type Playback} from './native'
import {motionScale,reduceMotion,smoothMotion} from './motion'
import {bloom,silk} from './visuals'
import './listening.css'

// This is playback motion, not a microphone or a simulated spectrum meter.
// Keep one bounded drawing surface even on a 4K TV. The video player never
// mounts this component when it is showing a movie.
const AudioVisual=memo(function AudioVisual({running,visual}:{running:boolean;visual:string}){
  const canvas=useRef<HTMLCanvasElement>(null)
  const phase=useRef(0)
  useEffect(()=>{
    const el=canvas.current,ctx=el?.getContext('2d')
    if(!el||!ctx)return
    const system=matchMedia('(prefers-reduced-motion: reduce)')
    let frame=0,last=0
    function draw(c:CanvasRenderingContext2D,t:number){
      c.clearRect(0,0,480,480)
      if(visual==='Silk')return silk(c,t)
      if(visual!=='Orbit')return bloom(c,visual==='Still'?0:t)
      const wash=c.createRadialGradient(242,216,0,240,240,233)
      wash.addColorStop(0,'rgba(250,104,33,.20)')
      wash.addColorStop(.61,'rgba(215,75,33,.11)')
      wash.addColorStop(1,'rgba(84,23,45,0)')
      c.fillStyle=wash
      c.fillRect(0,0,480,480)
      c.globalCompositeOperation='lighter'
      const spin=.76+.33*Math.sin(t*.83),tilt=.48*Math.cos(t*.59)
      const cs=Math.cos(spin),ss=Math.sin(spin),ct=Math.cos(tilt),st=Math.sin(tilt)
      const ribbon=c.createLinearGradient(76,80,367,387)
      ribbon.addColorStop(0,'#ffab49')
      ribbon.addColorStop(.36,'#ff702e')
      ribbon.addColorStop(.65,'#ff4755')
      ribbon.addColorStop(1,'#9183ff')
      c.strokeStyle=ribbon
      for(let i=0;i<36;i++){
        const a=i*Math.PI/36
        const wave=Math.sin(2*a+t)
        const radius=151+18*wave
        const ca=Math.cos(a),sa=Math.sin(a)
        c.beginPath()
        for(let j=0;j<=96;j++){
          const b=j*Math.PI/48
          const r=radius+14*Math.sin(3*b+2*a-t)+9*Math.cos(2*b-2*a+t)
          const u=r*Math.cos(b),y=r*Math.sin(b)
          const x=u*ca,z=u*sa+30*Math.sin(2*b+t)
          const depth=cs*z-ss*x,k=570/(570-st*y-ct*depth)
          const px=240+k*(cs*x+ss*z),py=240+k*(ct*y-st*depth)
          if(j===0)c.moveTo(px,py)
          else c.lineTo(px,py)
        }
        c.closePath()
        c.lineWidth=1.25+.55*wave
        c.globalAlpha=.54+.21*wave
        c.stroke()
      }
      c.globalAlpha=1
      c.globalCompositeOperation='source-over'
    }
    let due=0
    function tick(now:number){
      if(!ctx||document.hidden)return
      if(now>=due){
        if(last)phase.current+=Math.min(64,now-last)*.00075/motionScale()
        last=now
        due=Math.max(due+1000/30,now+1000/60)
        draw(ctx,phase.current)
      }
      frame=requestAnimationFrame(tick)
    }
    function refresh(){
      cancelAnimationFrame(frame)
      last=due=0
      if(!ctx||document.hidden)return
      draw(ctx,phase.current)
      if(running&&visual!=='Still'&&!reduceMotion()&&smoothMotion()){
        last=performance.now()
        due=last+1000/30
        frame=requestAnimationFrame(tick)
      }
    }
    system.addListener(refresh)
    document.addEventListener('visibilitychange',refresh)
    refresh()
    return ()=>{
      cancelAnimationFrame(frame)
      system.removeListener(refresh)
      document.removeEventListener('visibilitychange',refresh)
    }
  },[running,visual])
  return <canvas ref={canvas} width="480" height="480" aria-hidden="true"/>
})

const sourceKeys=['Audio source','Audio sample rate','Audio bitrate','Audio output']
function reading(status:Playback,label:string){
  return status.info.find(([key,value])=>key===label&&value.trim()&&value!=='—')?.[1]
}
export function Listening({title,status,covered}:{title:string;status:Playback;covered:boolean}){
  const choice=useHost('settings').flatMap(g=>g.settings).find(s=>s.key==='audioVisual')
  const visual=choice?.values[choice.index]||'Bloom'
  const source=reading(status,'Audio source')||status.audio.find(track=>track.selected)?.name
  const format=[source,reading(status,'Audio sample rate'),reading(status,'Audio bitrate')].filter(Boolean)
  return <div className="listening" data-visual={visual}>
    <AudioVisual running={!covered&&!status.buffering&&status.state==='playing'} visual={visual}/>
    <div className="listening-label">
      <span><Icon name={status.localServer?'cast':'audio'} size={17}/>{status.localServer?'Shared audio':'Audio'}</span>
      <h1 dir="auto">{title}</h1>
      {!!format.length&&<p>{format.join(' · ')}</p>}
    </div>
  </div>
}

// Only present settings published by this native player. These choices are
// stored on the receiving device. They never change the sender's decoder.
const qualityKeys=['output','tvSound','channels','spatialMode','surround','restore','audioNoise','eq','gain','compressor','normalize','boostSound']
const quickAudio=['output','tvSound','channels','restore']
export function AudioQuality({status}:{status:Playback}){
  const groups=useHost('settings')
  const [editing,edit]=useState('')
  const [expanded,expand]=useState(false)
  const lastChoice=useRef('')
  const settings=groups.flatMap(group=>group.settings)
  const visual=settings.find(s=>s.key==='audioVisual')
  const options=settings.filter(s=>qualityKeys.includes(s.key))
  const selected=options.find(s=>s.key===editing)
  const more=options.filter(s=>!quickAudio.includes(s.key))
  const details=sourceKeys.filter(key=>reading(status,key))
  const panel=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    if(document.body.dataset.remote!=='true')return
    const root=panel.current
    const previous=!editing&&lastChoice.current?root?.querySelector<HTMLElement>('[data-setting="'+lastChoice.current+'"]'):null
    const focus=previous||root?.querySelector<HTMLElement>('[aria-pressed=true],button[data-setting],.quality-more')
    focus?.focus({preventScroll:true})
    focus?.scrollIntoView({block:'nearest'})
  },[editing])
  const row=(s:typeof options[number])=><button key={s.key} data-setting={s.key} className="choice"
      onClick={()=>{lastChoice.current=s.key;edit(s.key)}}>
    <span>{s.label}</span><span>{s.values[s.index]} <Icon name="right" size={15}/></span>
  </button>
  return <div className="audio-quality" ref={panel}>
    {selected?<><button className="choice" onClick={()=>edit('')}><Icon name="back" size={16}/>{selected.label}</button>
      {selected.values.map((label,index)=><button key={index} className="choice" aria-pressed={index===selected.index}
        onClick={()=>{send('setting',{key:selected.key,index});edit('')}}>{label}{index===selected.index&&<Icon name="check" size={16}/>}</button>)}
      <p>Applies on this device from the next playback.</p>
      {selected.hint&&<p>{selected.hint}</p>}</>:<>
      {!expanded&&visual&&<div className="visual-picker" role="group" aria-label="Audio visual">
        {visual.values.map((label,index)=><button key={label} type="button" aria-pressed={index===visual.index}
          data-look={label} onClick={()=>send('setting',{key:visual.key,index})}>
          <i aria-hidden="true"/>{label}</button>)}
      </div>}
      <div className="quality-list">
        {!expanded&&options.filter(s=>quickAudio.includes(s.key)).map(row)}
        {(more.length>0||details.length>0)&&<>
          <button className="choice quality-more" aria-expanded={expanded} aria-controls="audio-details"
            onClick={()=>expand(!expanded)}>{expanded?'Fewer options':'More options'}<Icon name="right" size={15}/></button>
          <div id="audio-details" hidden={!expanded}>
            {more.map(row)}
            {details.map(key=><div key={key} className="quality-reading">
              <span>{key.replace('Audio ','')}</span><b>{reading(status,key)}</b>
            </div>)}
          </div>
        </>}
      </div>
    </>}
  </div>
}
