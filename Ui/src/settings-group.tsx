import {useLayoutEffect,useRef,useState,type CSSProperties,type ReactNode} from 'react'
import {Icon} from './icons'
import {motionScale,reduceMotion,smoothMotion} from './motion'

// Filled, high-contrast glyphs drawn on a shared 24-unit grid. Use even-odd
// cutouts so the tile gradient shows through on every theme.
const symbols:Record<string,[string,ReactNode]>={
  Home:['#fa8217',<path d="M1.1 10.4 10.7 2a2 2 0 0 1 2.6 0l3.2 2.8V3.6q0-.7.7-.7h1.6q.7 0 .7.7v3.8l3.4 3a1.23 1.23 0 0 1-1.6 1.9L12 4.2l-9.3 8.1a1.23 1.23 0 0 1-1.6-1.9ZM4.1 12.6 12 5.8l7.9 6.8v7.5q0 1.6-1.6 1.6h-3.8v-6.6q0-1-1-1h-3q-1 0-1 1v6.6H5.7q-1.6 0-1.6-1.6Z"/>],
  Stream:['#0984ee',<><circle cx="12" cy="12" r="2.5"/><path fill="none" stroke="currentColor" strokeWidth="2.15" d="M7.6 7.5a6.3 6.3 0 0 0 0 9M16.4 7.5a6.3 6.3 0 0 1 0 9M5 4.5a10.2 10.2 0 0 0 0 15M19 4.5a10.2 10.2 0 0 1 0 15"/></>],
  Playback:['#f43653',<path d="M6.8 2.5q-2-1.2-2 1.2v16.6q0 2.4 2 1.2L21 13.3q2.1-1.3 0-2.6Z"/>],
  Appearance:['#8a54e6',<path d="M12 1a11 11 0 1 0 0 22 11 11 0 1 0 0-22ZM12 3.4a8.6 8.6 0 1 1 0 17.2Z"/>],
  Controls:['#677385',<g stroke="currentColor" strokeWidth="2.1">
    <path d="M2 5h3m8 0h9M2 12h9m8 0h3M2 19h3m8 0h9"/>
    <g fill="none"><circle cx="9" cy="5" r="2.4"/><circle cx="15" cy="12" r="2.4"/><circle cx="9" cy="19" r="2.4"/></g>
  </g>],
  'Auto pause':['#5263db',<path d="M12 1a11 11 0 1 0 0 22 11 11 0 1 0 0-22ZM8 7h2.8v10H8ZM13.2 7H16v10h-2.8Z"/>],
  Video:['#22ae56',<path d="M4.2 4.4H13q3.2 0 3.2 3.2v8.8q0 3.2-3.2 3.2H4.2Q1 19.6 1 16.4V7.6q0-3.2 3.2-3.2Zm13.6 5 3.9-3.1q1.6-1.3 1.6.7v10q0 2-1.6.7l-3.9-3.1Z"/>],
  Picture:['#c44299',<><circle cx="7" cy="7.8" r="2.3"/><path d="M2 18.7V17l5-5 3.4 3.4 6.1-7 5.5 6.4v3.9L20.7 20H3.3Z"/><rect x="1.8" y="3.5" width="20.4" height="16.8" rx="3" strokeWidth="2" stroke="currentColor" fill="none"/></>],
  Audio:['#ef354c',<><path d="M2.5 8H6l5-4.5q1.6-1.4 1.6.7v15.6q0 2.1-1.6.7L6 16H2.5Q1 16 1 14.5v-5Q1 8 2.5 8Z"/><path fill="none" stroke="currentColor" strokeWidth="2.05" d="M16 7.6a6.8 6.8 0 0 1 0 8.8M19.2 4.4a11.2 11.2 0 0 1 0 15.2"/></>],
  'Graphic equalizer':['#ef354c',<path fill="none" stroke="currentColor" strokeWidth="2.5" d="M2.6 10v4m4.7-8v12M12 2v20m4.7-15v10m4.7-8v6"/>],
  Subtitles:['#0d86ea',<path d="M1 6.5Q1 3 4.5 3h15Q23 3 23 6.5v9q0 3.5-3.5 3.5H10l-4.5 3.3q-1 .7-1-.5V19Q1 19 1 15.5ZM4 9v2h8V9Zm10 0v2h6V9ZM4 13v2h4v-2Zm6 0v2h10v-2Z"/>],
  Files:['#169fea',<path d="M1 6q0-2.7 2.7-2.7h4.1q1.2 0 2 1L11.3 6h9Q23 6 23 8.6H1Zm0 4h22v7.9q0 2.8-2.8 2.8H3.8Q1 20.7 1 17.9Z"/>],
}
export function SettingsSymbol({name}:{name:string}){
  const symbol=symbols[name]
  return <span className="setting-symbol" aria-hidden="true" style={{'--symbol':symbol?.[0]} as CSSProperties}>
    {symbol?<svg viewBox="0 0 24 24" fill="currentColor" fillRule="evenodd" strokeLinecap="round" focusable="false">{symbol[1]}</svg>:
      <Icon name="settings" size={18}/>}
  </span>
}

// Keep the chosen heading in view while a taller group above it closes.
// Give scroll control back as soon as the next gesture or D-pad event starts.
export function useSettingsScroll(){
  const release=useRef<()=>void>(()=>{})
  useLayoutEffect(()=>()=>release.current(),[])
  return (button:HTMLButtonElement,opening:boolean)=>{
    release.current()
    const list=button.closest<HTMLElement>('.panel-content')
    const search=list?.querySelector<HTMLElement>('.setting-search')
    if(!list||!search)return
    const initial=button.getBoundingClientRect().top
    const start=performance.now()
    const duration=reduceMotion()||!button.animate?0:340*motionScale()
    let frame=0
    const interrupts=['keydown','input','wheel','pointerdown','touchstart']
    const stop=()=>{
      cancelAnimationFrame(frame)
      for(const name of interrupts)document.removeEventListener(name,stop,true)
    }
    function follow(now:number){
      if(!button.isConnected||!list||!search)return stop()
      const progress=duration?Math.min(1,Math.max(0,(now-start)/duration)):1
      const header=button.getBoundingClientRect()
      const viewport=list.getBoundingClientRect()
      const top=Math.max(viewport.top,search.getBoundingClientRect().bottom)+2
      const destination=opening?top:Math.max(top,Math.min(initial,viewport.bottom-header.height))
      const desired=destination+(initial-destination)*(1-progress)**3
      list.scrollTop+=header.top-desired
      // A busy WebView may present the first frame late. Keep the header
      // pinned until the two animated heights have reached their final size.
      const settling=duration&&Array.from(list.querySelectorAll('.settings-options')).some(
        pane=>pane.getAnimations?.().some(animation=>animation.playState==='running'))
      if(progress<1||settling&&now-start<duration*3)frame=requestAnimationFrame(follow)
      else stop()
    }
    release.current=stop
    for(const name of interrupts)document.addEventListener(name,stop,{capture:true,passive:true})
    frame=requestAnimationFrame(follow)
  }
}

// Measure only the active group. Closed groups should not keep every
// preference mounted, or remain reachable with a TV remote during collapse.
export function SettingOptions({open,filtering,children}:{open:boolean;filtering:boolean;children:ReactNode}){
  const [mounted,keep]=useState(open)
  const pane=useRef<HTMLDivElement>(null)
  const current=useRef<Animation|null>(null)
  const previous=useRef(open)
  useLayoutEffect(()=>{
    const el=pane.current
    const changed=previous.current!==open
    previous.current=open
    if(!el)return
    if(!changed&&!current.current)return
    const running=current.current
    const from=running?el.getBoundingClientRect().height:open?0:el.scrollHeight
    running?.cancel()
    current.current=null
    if(!changed||filtering||reduceMotion()||!el.animate){
      keep(open)
      return
    }
    if(open)keep(true)
    const target=open?el.scrollHeight:0
    const animation=el.animate([
      {height:from+'px',overflow:'hidden'},
      {height:target+'px',overflow:'hidden'}
    ],{
      duration:(open?340:290)*motionScale(),
      easing:smoothMotion()?'cubic-bezier(.22,.78,.23,1)':'ease-out',
    })
    current.current=animation
    animation.onfinish=()=>{
      if(current.current!==animation)return
      current.current=null
      if(!open)keep(false)
    }
  },[open,filtering])
  useLayoutEffect(()=>()=>{current.current?.cancel()},[])
  if(!open&&!mounted)return null
  return <div className="settings-options" ref={pane} inert={!open} aria-hidden={!open||undefined}>{children}</div>
}
