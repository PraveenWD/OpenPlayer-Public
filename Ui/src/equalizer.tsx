import {useCallback,useEffect,useLayoutEffect,useRef,useState,type CSSProperties} from 'react'
import {send,type Group,type Setting} from './native'
import './equalizer.css'

// Storage index zero means neutral on both hosts. Never treat a storage
// index as the slider position or assume preset gains are the same on each device.
const gain=(value:string)=>Number.parseFloat(value.replace('−','-'))
const db=(s:Setting)=>gain(s.values[s.index])
const signed=(n:number)=>n<0?'−'+Math.abs(n):n>0?'+'+n:'0'
const set=(key:string,index:number)=>send('setting',{key,index})

export function equalizerSettings(groups:Group[]){
  const preset=groups.find(g=>g.settings.some(s=>s.key==='eq'))?.settings.find(s=>s.key==='eq')
  const group=groups.find(g=>g.settings.some(s=>s.key==='eqPreamp'))
  if(!preset||!group||!preset.values.includes('Custom')||!preset.values.includes('Off'))return
  const [preamp,...bands]=group.settings
  if(preamp?.key!=='eqPreamp'||bands.length!==10||bands.some(s=>!/^eq\d+$/.test(s.key)))return
  const scale=preamp.values.map(gain).sort((a,b)=>a-b)
  const step=scale[1]-scale[0]
  if(!(step>0)||!scale.includes(0)||scale.some((n,i)=>n!==scale[0]+step*i))return
  if(group.settings.some(s=>s.values.length!==scale.length||s.values.some((v,i)=>v!==preamp.values[i])))return
  return {group,preset,preamp,bands,min:scale[0],max:scale[scale.length-1],step}
}
type Controls=NonNullable<ReturnType<typeof equalizerSettings>>

type Adjust=(setting:Setting,value:number)=>void
function GainSlider({setting,controls,preamp=false,change,pending}:{
  setting:Setting;controls:Controls;preamp?:boolean;change:Adjust;pending?:{key:string;value:number}
}){
  const {min,max,step}=controls
  const value=pending?.key===setting.key?pending.value:db(setting)
  const percent=(n:number)=>100*(n-min)/(max-min)+'%'
  const style={'--eq-start':percent(Math.min(0,value)),'--eq-end':percent(Math.max(0,value))} as CSSProperties
  const label=setting.label.replace(' kHz','k').replace(' Hz','')
  return <label className={preamp?'eq-preamp':'eq-band'}>
    <span>{label}</span>
    <span className="eq-run">
      <input type="range" min={min} max={max} step={step} style={style}
        aria-label={setting.label} aria-orientation={preamp?'horizontal':'vertical'}
        aria-valuetext={signed(value)+' dB'} value={value} onChange={event=>change(setting,event.currentTarget.valueAsNumber)}/>
    </span>
    <b aria-hidden="true">{signed(value)}{preamp?' dB':''}</b>
  </label>
}

export function Equalizer({controls,close}:{controls:Controls;close:()=>void}){
  const {preset,preamp,bands,min,max,step}=controls
  const editor=useRef<HTMLDivElement>(null)
  const reset=useRef<HTMLButtonElement>(null)
  const done=useRef<HTMLButtonElement>(null)
  // Keep a drag responsive while the native settings snapshot arrives.
  const [pending,show]=useState<{key:string;value:number}>()
  const change=useCallback<Adjust>((setting,n)=>{
    const index=setting.values.findIndex(v=>gain(v)===n)
    if(index<0)return
    show({key:setting.key,value:n})
    set(setting.key,index)
  },[])
  useLayoutEffect(()=>{
    if(pending&&controls.group.settings.some(s=>s.key===pending.key&&db(s)===pending.value))show(undefined)
  },[pending,controls.group])
  const off=preset.values.indexOf('Off')
  const dirty=controls.group.settings.filter(s=>db(s)!==0)
  function flatten(){
    // Changing any level selects Custom, so restore Off after all changed bands.
    show(undefined)
    for(const s of dirty)set(s.key,s.values.findIndex(v=>gain(v)===0))
    set(preset.key,off)
    if(document.body.dataset.remote==='true')done.current?.focus()
  }
  useEffect(()=>{
    // The global TV navigator handles the rest of the panel. Move across
    // bands with Left/Right, adjust with Up/Down, and exit the bank with OK.
    const navigate=(event:KeyboardEvent)=>{
      if(event.defaultPrevented||event.altKey||event.metaKey||event.ctrlKey)return
      const input=event.target
      if(!(input instanceof HTMLInputElement)||!editor.current?.contains(input))return
      const key=event.key
      const bank=Array.from(editor.current.querySelectorAll<HTMLInputElement>('.eq-band input'))
      const index=bank.indexOf(input)
      const horizontal=key==='ArrowLeft'||key==='ArrowRight'
      const vertical=key==='ArrowUp'||key==='ArrowDown'
      const fromPreamp=index<0
      if((fromPreamp&&vertical)||(!horizontal&&!vertical&&key!=='Enter'&&key!=='0'))return
      document.body.dataset.remote='true'
      event.preventDefault()
      if(key==='Enter'){
        if(fromPreamp)bank[0]?.focus()
        else done.current?.focus()
      }else if(horizontal&&!fromPreamp){
        const right=key==='ArrowRight'
        const target=bank[index+(right?1:-1)]??(right?
          (reset.current?.disabled?done.current:reset.current):editor.current.querySelector<HTMLInputElement>('.eq-preamp input'))
        target?.focus()
      }else{
        const amount=key==='ArrowUp'||key==='ArrowRight'?step:-step
        const value=key==='0'?0:input.valueAsNumber+amount
        if(value<min||value>max||input.valueAsNumber===value)return
        // Bridge-generated TV events do not apply native input defaults.
        change(fromPreamp?preamp:bands[index],value)
      }
    }
    window.addEventListener('keydown',navigate,true)
    return ()=>window.removeEventListener('keydown',navigate,true)
  },[min,max,step,change,bands,preamp])
  return <div className="eq-editor" ref={editor}>
    <div className="eq-presets" role="group" aria-label="Equalizer preset">
      {preset.values.map((name,index)=>
        <button key={name} aria-pressed={preset.index===index} onClick={()=>set(preset.key,index)}>{name}</button>)}
    </div>
    <div className="eq-heading"><h3>Custom levels</h3>
      <span>{signed(min)} to {signed(max)} dB</span>
    </div>
    <GainSlider setting={preamp} controls={controls} change={change} pending={pending} preamp/>
    <div className="eq-grid" role="group" aria-label="Frequency bands">
      {bands.map(s=><GainSlider setting={s} key={s.key} controls={controls} change={change} pending={pending}/>)}
    </div>
    <p>Changing a level selects Custom for the next video. Lower the preamp if sound distorts. Passthrough skips EQ.</p>
    <div className="eq-actions">
      <button ref={reset} disabled={!dirty.length&&preset.index===off} onClick={flatten}>Reset</button>
      <button ref={done} onClick={close}>Done</button>
    </div>
  </div>
}
