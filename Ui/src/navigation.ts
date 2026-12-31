import {motionScale,reduceMotion,smoothMotion} from './motion'
import {useEffect, type RefObject} from 'react'

export function autoFocusElement(selector:string, always=false, preserve?:string) {
  requestAnimationFrame(()=>{
    if(preserve&&document.activeElement?.matches(preserve))return
    const next=document.querySelector<HTMLElement>(selector)
    if (next && (always||document.body.dataset.remote==='true')) next.focus({preventScroll:true})
  })
}

export function useKey(handler:(event:KeyboardEvent)=>boolean) {
  useEffect(()=>{
    const listener=(e:KeyboardEvent)=>{
      if (e.defaultPrevented || e.metaKey || e.altKey) return
      if (handler(e)) {
        e.preventDefault()
        e.stopPropagation()
      }
    }
    document.addEventListener('keydown',listener,true)
    return ()=>document.removeEventListener('keydown',listener,true)
  })
}

// Directional focus for keyboards and remotes. Keep focus within an open sheet.
export function arrows(event:KeyboardEvent) {
  const {key}=event
  // Chromium 52 on Android 7 throws on a descendant selector inside :not().
  const container=Array.from(document.querySelectorAll<HTMLElement>('[role=dialog]'))
    .find(dialog=>!dialog.closest('[inert]')) || document.body
  const active=document.activeElement as HTMLElement|null
  if (key==='Enter' && active?.tagName==='BUTTON' && !event.isTrusted) {
    active.click()
    return true
  }
  if (!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','Tab'].includes(key)) return false
  document.body.dataset.remote='true'
  const sideways=key==='ArrowLeft'||key==='ArrowRight'
  const sign=key==='ArrowUp'||key==='ArrowLeft'?-1:1
  if (active instanceof HTMLInputElement && sideways) return false
  const tile=active?.closest<HTMLElement>('.review-track article')
  if(tile&&active&&key!=='Tab'&&container.contains(tile)){
    const remove=active.matches('.review-remove')
    const peer=sign<0?tile.previousElementSibling:tile.nextElementSibling
    const target=sideways?peer?.querySelector<HTMLElement>(remove?'.review-remove':'.review-select'):
      (sign>0&&remove||sign<0&&!remove)?tile.querySelector<HTMLElement>(remove?'.review-select':'.review-remove'):null
    if(target){
      target.focus({preventScroll:true})
      target.closest('article')?.scrollIntoView({block:'nearest',inline:'nearest',behavior:reduceMotion()?'instant':'smooth'})
      return true
    }
    if(sideways)return true
  }
  // Horizontal navigation follows the stable slots, even mid-animation.
  // Info, Watch and Remove remain reachable via Tab or vertical navigation.
  if(sideways&&active?.matches('.poster-face')&&container.contains(active)){
    const slot=active.closest<HTMLElement>('.poster-slot')
    const next=sign<0?slot?.previousElementSibling:slot?.nextElementSibling
    if(slot&&next instanceof HTMLElement&&next.offsetTop===slot.offsetTop){
      const face=next.matches('.all-card')?next:next.querySelector<HTMLElement>('.poster-face')
      face?.focus({preventScroll:true})
      next.scrollIntoView({behavior:reduceMotion()?'auto':'smooth',block:'nearest',inline:'nearest'})
    }
    return true
  }
  if(container.matches('.episode-picker') && active && key!=='Tab'){
    const tab=container.querySelector<HTMLElement>('.seasons [aria-pressed=true]')
    const strip=container.querySelector<HTMLElement>('.episode-list')!
    const close=container.querySelector<HTMLElement>('[aria-label="Close Episodes"]')
    const inList=active.closest('.episode-list')
    const inTabs=active.closest('.seasons')
    let next:HTMLElement|null=null
    if(sideways&&(inList||inTabs)){
      next=(sign>0?active.nextElementSibling:active.previousElementSibling) as HTMLElement|null
      if(!next&&inTabs&&sign>0)next=close
    }else if(active===close&&key==='ArrowLeft')next=tab
    else if(key==='ArrowUp')next=inList?(tab||close):close
    else if(key==='ArrowDown'&&!inList){
      const rect=strip.getBoundingClientRect()
      const last=strip.querySelector<HTMLElement>('[data-recent]')
      const visible=(el:HTMLElement)=>{
        const box=el.getBoundingClientRect()
        return box.left>=rect.left-2&&box.right<=rect.right+2
      }
      next=last&&visible(last)?last:[...strip.querySelectorAll<HTMLElement>('.episode')].find(visible)||null
    }
    if(next){
      next.focus({preventScroll:true})
      next.scrollIntoView({behavior:reduceMotion()?'instant':'smooth',block:'nearest',inline:'nearest'})
    }
    return true
  }
  // Keep Left and Right inside a title's actions until we reach an end.
  // At TV widths the centre of a track card can be nearer than Play.
  if(sideways&&active&&container.contains(active)){
    const actions=active.closest('.detail-actions')
    if(actions){
      const buttons=Array.from(actions.querySelectorAll<HTMLButtonElement>('button:not(:disabled)'))
        .filter(b=>b.offsetWidth&&b.offsetHeight&&getComputedStyle(b).visibility!=='hidden')
      const at=buttons.findIndex(b=>b===active)
      const next=at>=0?buttons[at+sign]:null
      if(next){
        next.focus({preventScroll:true})
        next.scrollIntoView({behavior:reduceMotion()?'auto':'smooth',block:'nearest',inline:'nearest'})
        return true
      }
    }
  }
  // More sits across the page from the language controls. Make it reachable
  // on a remote without moving the fixed Search, Home and Share rail.
  if(active&&!container.matches('[role=dialog]')&&!sideways){
    const film=active.closest('.detail.film')
    const toggle=film?.querySelector<HTMLElement>('.recommend-toggle')
    let next:HTMLElement|null|undefined
    if(toggle&&key==='ArrowDown'&&active.closest('.inline-languages'))next=toggle
    if(active===toggle&&key==='ArrowUp')next=film?.querySelector('.inline-languages button:last-child')
    if(active===toggle&&key==='ArrowDown')next=film?.querySelector('.recommend-episodes .episode')
    if(next){
      next.focus({preventScroll:true})
      next.scrollIntoView({behavior:reduceMotion()?'auto':'smooth',block:'nearest',inline:'nearest'})
      return true
    }
  }
  // Keep row transitions deterministic. Spatial distance alone can jump
  // straight from Play to a thumbnail when the season row starts farther right.
  const picks=active?.closest<HTMLElement>('.recommend-episodes')
  const series=picks||active?.closest<HTMLElement>('.widescreen')
  if(series&&active&&!container.matches('[role=dialog]')){
    const seasons=active.closest('.seasons')
    const episodes=active.closest('.episode-list')
    const actions=active.closest('.detail-actions')
    const selected='.seasons button[aria-pressed=true]'
    let target:HTMLElement|null=null
    if((actions&&key==='ArrowDown')||(episodes&&key==='ArrowUp'))target=picks?picks.closest('.recommend-switch')?.querySelector('.recommend-toggle')||null:series.querySelector(selected)
    if(seasons&&key==='ArrowUp')target=picks?picks.closest('.recommend-switch')?.querySelector('.recommend-toggle')||null:series.querySelector('[data-detail-play]')
    if(seasons&&key==='ArrowDown'){
      const list=series.querySelector('.episode-list')
      const box=list?.getBoundingClientRect()
      if(list&&box){
        // Return to the last visited visible card, or to the first in a new season.
        target=list.querySelector('.episode[data-recent]')||
          Array.from(list.querySelectorAll<HTMLElement>('.episode')).find(el=>el.getBoundingClientRect().left>=box.left-2)||null
      }
    }
    if((episodes||seasons)&&sideways) {
      target=(sign<0?active.previousElementSibling:active.nextElementSibling) as HTMLElement|null
      if(!target&&sign>0)return true
    }
    if(target){
      target.focus({preventScroll:true})
      target.scrollIntoView({behavior:reduceMotion()?'auto':'smooth',block:'nearest',inline:'nearest'})
      return true
    }
  }
  const targets=Array.from(container.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),[tabindex="0"]'))
    .filter(el=>el.offsetWidth && el.offsetHeight && getComputedStyle(el).visibility!=='hidden' && !el.closest('[inert]')&&!el.matches('.detail-library .poster-face[tabindex="-1"]'))
  if (!targets.length) return true
  const index=active?targets.indexOf(active):-1
  let next=targets[0]
  if (key==='Tab') next=targets[(index+(event.shiftKey?-1:1)+targets.length)%targets.length]
  else if (active && index!==-1) {
    const a=active.getBoundingClientRect()
    let best=Number.POSITIVE_INFINITY
    next=active
    for (const other of targets) {
      if (other===active) continue
      const b=other.getBoundingClientRect()
      const x=(b.left+b.right-a.left-a.right)/2, y=(b.top+b.bottom-a.top-a.bottom)/2
      const distance=sign*(sideways?x:y)
      const off=Math.abs(sideways?y:x)
      const overlap=sideways ? (a.bottom>b.top+3 && b.bottom>a.top+3) : (a.right>b.left+3 && b.right>a.left+3)
      if (distance<=3 || (!overlap && off>distance*1.9)) continue
      const score=distance+off*(overlap?.18:3.6)
      if (score<best) {next=other;best=score}
    }
  }
  // Enter a recommendation on Info. Down from the language cards must
  // never land on Watch just because it is a few pixels closer.
  const suggested=next.closest<HTMLElement>('.detail-library .poster-slot')
  if(suggested&&!sideways&&key!=='Tab'&&next!==active){
    next=suggested.querySelector<HTMLButtonElement>('.poster-actions button')||next
  }
  next.focus({preventScroll:true})
  ;(suggested||next).scrollIntoView({behavior:reduceMotion()?'auto':'smooth',block:'nearest',inline:'nearest'})
  return true
}
document.addEventListener('pointerdown',()=>{document.body.dataset.remote='false'},true)

// Smooth wheel notches without slowing high-resolution trackpad or touch
// events. Cancel an in-flight movement on any direct manipulation.
export function useWheelScroll(root:RefObject<HTMLElement|null>,enabled:boolean){
  useEffect(()=>{
    const surface=root.current
    if(!surface||!enabled)return
    let frame=0,target=0,previous=0
    function cancel(){
      if(frame)cancelAnimationFrame(frame)
      frame=0
    }
    function tick(now:number){
      frame=0
      if(!surface?.isConnected||reduceMotion())return
      const step=target-surface.scrollTop
      if(Math.abs(step)<1){surface.scrollTop=target;return}
      const alpha=1-Math.exp(-Math.max(6,Math.min(48,now-previous))/(62*motionScale()))
      previous=now
      const before=surface.scrollTop
      surface.scrollTop+=step*alpha
      if(surface.scrollTop===before){surface.scrollTop=target;return}
      frame=requestAnimationFrame(tick)
    }
    function wheel(e:WheelEvent){
      if(!surface||e.defaultPrevented||!e.cancelable||e.ctrlKey||e.shiftKey||e.altKey||
         e.deltaX||!e.deltaY||!smoothMotion()||reduceMotion()||
         (!e.deltaMode&&(Math.abs(e.deltaY)<75||!Number.isInteger(e.deltaY)))){cancel();return}
      const max=surface.scrollHeight-surface.clientHeight
      if(max<=0)return
      const delta=e.deltaY*(e.deltaMode===1?34:e.deltaMode===2?surface.clientHeight:1)
      if(!frame||Math.sign(delta)!==Math.sign(target-surface.scrollTop))target=surface.scrollTop
      target=Math.max(0,Math.min(max,target+delta))
      e.preventDefault()
      if(!frame){previous=performance.now()-10;frame=requestAnimationFrame(tick)}
    }
    surface.addEventListener('wheel',wheel,{passive:false})
    surface.addEventListener('pointerdown',cancel,true)
    document.addEventListener('keydown',cancel,true)
    return ()=>{
      cancel()
      surface.removeEventListener('wheel',wheel)
      surface.removeEventListener('pointerdown',cancel,true)
      document.removeEventListener('keydown',cancel,true)
    }
  },[root,enabled])
}
