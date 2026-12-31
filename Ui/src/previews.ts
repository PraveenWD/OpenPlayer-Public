import {useEffect,useRef,useState,type RefObject} from 'react'
import {preference,send,useHost,useSurface} from './native'

// A sample owns one native video surface. Scrolling away, switching apps or
// moving focus to another title releases it. A later visit can request it again.
export function useTitlePreview(id:number,blocked:boolean,sheet:RefObject<HTMLElement|null>,home=false) {
  useHost('settings')
  const party=useHost('party')
  const video=useSurface()
  const playing=!!video&&!video.sample
  const returning=useRef(false)
  const [target,focus]=useState(id)
  const allow=preference('previews')==='On'&&preference('low')!=='On'&&(!party||party.role==='off')&&!party?.connecting
  useEffect(()=>{
    if(playing){returning.current=true;return}
    const root=sheet.current
    if(!root||!target||!allow||blocked)return
    // Back restores a still poster. Only another intentional browse (a new
    // title, or scrolling away and returning) may start a fresh sample.
    let hold=returning.current
    returning.current=false
    const reduced=matchMedia('(prefers-reduced-motion:reduce)')
    const viewport=home?root.closest<HTMLElement>('.feed')||root:root
    let timer=0,timeout=0,defocus=0
    let sent=false,interacted=false,away=false
    // Even a short title can have only a few pixels of room to scroll.
    // Reading credits should stop a sample as soon as the header leaves.
    const scrolled=()=>viewport.scrollTop>(home?viewport.clientHeight*.15:4)
    function visible(){
      return !interacted&&!away&&!document.hidden&&!reduced.matches&&!scrolled()
    }
    function stop(){
      window.clearTimeout(timer)
      window.clearTimeout(timeout)
      timer=timeout=0
      if(sent)send('stopPreview',{id:target})
      sent=false
    }
    function schedule(){
      if(scrolled())hold=false
      if(!visible()){stop();return}
      if(hold||timer||sent)return
      timer=window.setTimeout(()=>{
        timer=0
        if(!visible())return
        // Keep the native picture aligned with the phone's inset hero.
        const bottom=home&&innerHeight>innerWidth?Math.min(1000,Math.ceil(root!.getBoundingClientRect().bottom*1000/innerHeight)):0
        send('preview',{id:target,bottom})
        sent=true
        // The host plays a finite sample. This watchdog only releases a stuck
        // decoder. A completed sample must not loop while the user reads.
        timeout=window.setTimeout(()=>{interacted=true;stop()},20000)
      },home?2300:target===id?1600:1050)
    }
    function cancel(){interacted=true;stop()}
    function blur(){
      // Moving between WebView children can briefly transfer native focus.
      window.clearTimeout(defocus)
      defocus=window.setTimeout(()=>{if(!document.hasFocus()){away=true;stop()}},250)
    }
    function resume(){
      window.clearTimeout(defocus)
      away=false
      schedule()
    }
    function keys(event:KeyboardEvent){
      if((event.target as Element)?.closest?.('.preview-sound'))return
      if(['Enter',' ','Escape','BrowserBack'].includes(event.key))cancel()
    }
    function pointing(event:Event){
      if((event.target as HTMLElement)?.closest('button:not(.preview-sound)'))cancel()
    }
    schedule()
    document.addEventListener('visibilitychange',schedule)
    document.addEventListener('keydown',keys,true)
    viewport.addEventListener('pointerdown',pointing,true)
    viewport.addEventListener('click',pointing,true)
    viewport.addEventListener('scroll',schedule,{passive:true})
    window.addEventListener('blur',blur)
    window.addEventListener('focus',resume)
    reduced.addListener(schedule)
    return ()=>{
      stop()
      window.clearTimeout(defocus)
      document.removeEventListener('visibilitychange',schedule)
      document.removeEventListener('keydown',keys,true)
      viewport.removeEventListener('pointerdown',pointing,true)
      viewport.removeEventListener('click',pointing,true)
      viewport.removeEventListener('scroll',schedule)
      window.removeEventListener('blur',blur)
      window.removeEventListener('focus',resume)
      reduced.removeListener(schedule)
    }
  },[allow,blocked,sheet,target,id,home,playing])
  return focus
}
