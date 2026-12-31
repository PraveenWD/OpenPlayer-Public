import {useCallback,useEffect,useLayoutEffect,useRef,type RefObject} from 'react'

// Shared with the CSS timing tokens. Direct gestures and playback clocks are unscaled.
export function motionScale(){
  const speed=document.documentElement.dataset.motionSpeed
  return speed==='Slow'?1.38:speed==='Fast'?.73:1
}
export function smoothMotion(){return document.documentElement.dataset.smooth!=='off'}

export function reduceMotion(){
  const mode=document.documentElement.dataset.motion
  return mode==='Reduced'||mode==='Off'||document.body.dataset.low==='true'||matchMedia('(prefers-reduced-motion:reduce)').matches
}

// A touch does not always focus its button, and the player makes the
// transport inert while the dialog is open. Capture the opener before React
// changes either. A submenu keeps the position of the original toolbar icon.
const openers=new WeakMap<HTMLElement,HTMLElement>()
let clicked:HTMLElement|undefined
function rememberButton(event:MouseEvent){
  const button=event.target instanceof Element?event.target.closest<HTMLElement>('button:not(:disabled)'):null
  if(!button||button.closest('[inert]'))return
  const parent=button.closest<HTMLElement>('[role=dialog]')
  const origin=parent?openers.get(parent):button
  if(!origin||!origin.closest('.navbar,.bottom-bar,.detail-tools,.title-share,.transport,.empty-home,.hero-actions'))return
  clicked=origin
  // Discard clicks that did not open a menu, including play/pause and seek.
  setTimeout(()=>{if(clicked===origin)clicked=undefined},0)
}

// A vertical title toolbar opens Share to its right. Horizontal controls
// open down or up. Measure the resting sheet, independent of its animation.
export function usePopupAnchor(ref:RefObject<HTMLElement|null>,title:string,rail=false){
  useLayoutEffect(()=>{
    const sheet=ref.current
    // Keyboard shortcuts and returning from a setting can reopen the menu
    // without a click. Use the visible gear as the same reference point.
    const settings=title==='Settings'?sheet?.closest('.app:not(.phone)'):null
    const gear=()=>settings?Array.from(settings.querySelectorAll<HTMLElement>('button[aria-label="Settings"]'))
      .find(el=>el.offsetWidth):undefined
    const origin=gear()||clicked
    if(!sheet||!origin?.isConnected||!sheet.parentElement)return
    clicked=undefined
    let button:HTMLElement=origin
    const shareRoot=button.matches('[aria-label="Share"]')?button.closest('.detail,.browse-page'):null
    if(shareRoot?.classList.contains('film'))sheet.dataset.movieShareOrigin='true'
    else delete sheet.dataset.movieShareOrigin
    const shade=sheet.parentElement
    openers.set(sheet,button)
    const place=()=>{
      // Rotation swaps the toolbar buttons. Follow the replacement and
      // return keyboard focus to that same visible button.
      if(shareRoot||settings){
        const current=settings?gear():shareRoot?.querySelector<HTMLElement>('button[aria-label="Share"]')
        if(!current){
          // A portrait title page hides its gear. Fall back to the normal
          // portrait sheet until there is an opener to follow again.
          if(settings){
            delete sheet.dataset.anchored
            sheet.style.removeProperty('--menu-width')
            sheet.style.removeProperty('--menu-height')
          }
          return
        }
        if(current!==button){
          watcher.unobserve(button)
          button=current
          watcher.observe(button)
          openers.set(sheet,button)
        }
      }
      const rect=button.getBoundingClientRect()
      if(!rect.width||!rect.height)return
      const box=shade.getBoundingClientRect()
      const edge=box.height<400?8:14
      const style=getComputedStyle(shade)
      const left=Math.max(edge,parseFloat(style.paddingLeft))
      const right=Math.max(edge,parseFloat(style.paddingRight))
      const top=Math.max(edge,parseFloat(style.paddingTop),parseFloat(style.getPropertyValue('--safe-t'))||0)
      const bottom=Math.max(edge,parseFloat(style.paddingBottom))
      const x=rect.left+rect.width/2-box.left,y=rect.top+rect.height/2-box.top
      if(!rail){
        // Keep the original Share button as the anchor for the entire flow.
        // A taller room or file review must not jump underneath the rail.
        const beside=shareRoot&&button.closest('.detail-nav')
        const above=shareRoot&&button.closest('.title-share')
        // Leave the library visible beside Settings. Keep the frame still
        // while a search, a section change or the footer changes its contents.
        const docked=settings&&box.width>box.height
        const dockTop=Math.max(top,rect.bottom-box.top)
        sheet.dataset.anchored=docked?'settings':beside?'right':above?'above':y<box.height/2?'top':'bottom'
        const widthLimit=parseFloat(style.getPropertyValue('--menu-width'))||56
        const heightLimit=parseFloat(style.getPropertyValue('--menu-height'))||74
        const limit=(size:number,percent:number,inset:number)=>Math.max(0,Math.min(size-inset,size*percent/100))+'px'
        sheet.style.setProperty('--menu-width',limit(box.width,widthLimit,left+right))
        const heading=beside?sheet.querySelector<HTMLElement>('.panel-header'):null
        const sideTop=heading?y-heading.offsetTop-heading.offsetHeight/2:top
        const down=rect.bottom-box.top+8,ceiling=rect.top-box.top-8
        // Reserve enough space for the heading and at least two touch targets
        // when a keyboard, a long title or a cutout reduces the usable height.
        const room=beside?box.height-bottom-sideTop:above?ceiling-top:0
        const inset=room>=184?Math.max(top+bottom,box.height-room):top+bottom
        sheet.style.setProperty('--menu-height',docked
          ?limit(box.height,100,dockTop+Math.max(bottom,parseFloat(style.getPropertyValue('--safe-b'))||0))
          :limit(box.height,heightLimit,inset))
        // offsetWidth and offsetHeight round to integers. Keep the fractional
        // border box so a panel cannot round past a gesture bar or cutout.
        // Computed sizes are independent of the opening scale animation.
        const size=getComputedStyle(sheet)
        const w=parseFloat(size.width)||sheet.offsetWidth,h=parseFloat(size.height)||sheet.offsetHeight
        const up=ceiling-h
        const desired=heading?sideTop:
          above&&up>=top?up:y<box.height/2?down:up
        const start=beside?rect.right-box.left+Math.max(8,rect.width*.28):
          above?rect.right-box.left-w:x-w/2
        sheet.style.setProperty('--menu-left',Math.max(left,Math.min(start,box.width-w-right))+'px')
        sheet.style.setProperty('--menu-top',(docked?dockTop:Math.max(top,Math.min(desired,box.height-h-bottom)))+'px')
      }
      sheet.style.transformOrigin=(x-sheet.offsetLeft)+'px '+(y-sheet.offsetTop)+'px'
      sheet.style.setProperty('--menu-start','scale(.68)')
    }
    const watcher=new ResizeObserver(place)
    place()
    // A quick tap can open Share while the title and its action row are
    // still entering. Transforms leave the observed element sizes unchanged.
    let frame=0
    if(shareRoot&&typeof shareRoot.getAnimations==='function'){
      const entering:Animation[]=[]
      for(let el:Element|null=button.parentElement;el&&shareRoot.contains(el);el=el.parentElement){
        entering.push(...el.getAnimations().filter(a=>a.effect?.getTiming().iterations!==Infinity))
      }
      const follow=()=>{
        place()
        if(entering.some(a=>a.playState==='running'||a.pending))frame=requestAnimationFrame(follow)
      }
      if(entering.length)frame=requestAnimationFrame(follow)
    }
    watcher.observe(sheet)
    watcher.observe(button)
    watcher.observe(shade)
    // On a half-turn Android can swap the cutout insets after the orientation
    // event. The shade and button stay the same size. Observe each inset as
    // a separate dimension so the menu follows the final toolbar position.
    const insets=shade.closest('.app.phone')?document.createElement('span'):null
    if(insets){
      insets.setAttribute('aria-hidden','true')
      insets.style.cssText='position:absolute;visibility:hidden;pointer-events:none;width:var(--cut-left,0px);height:var(--cut-right,0px)'
      shade.appendChild(insets)
      watcher.observe(insets)
    }
    // A hidden toolbar can already be zero-sized when React swaps its icon.
    // ResizeObserver alone won't see the replacement in that case.
    const toolbarRoot=shareRoot||settings
    const replacements=toolbarRoot?new MutationObserver(()=>{
      if(!button.isConnected||!button.offsetWidth||!button.matches(settings?'[aria-label="Settings"]':'[aria-label="Share"]'))place()
    }):null
    if(toolbarRoot)replacements?.observe(toolbarRoot,{subtree:true,childList:true})
    // A fast tap can arrive while the page is still translating. Finishing
    // that animation changes the button's position without resizing it.
    const settled=(event:Event)=>{
      if(event.target instanceof Element&&event.target.contains(button))place()
    }
    shareRoot?.addEventListener('animationend',settled)
    shareRoot?.addEventListener('transitionend',settled)
    shareRoot?.addEventListener('scroll',settled,true)
    window.addEventListener('resize',place)
    // A 180° turn can move the camera cutout without resizing the viewport.
    const turned=()=>{cancelAnimationFrame(frame);frame=requestAnimationFrame(place)}
    window.screen.orientation?.addEventListener?.('change',turned)
    return ()=>{
      cancelAnimationFrame(frame)
      watcher.disconnect()
      insets?.remove()
      replacements?.disconnect()
      shareRoot?.removeEventListener('animationend',settled)
      shareRoot?.removeEventListener('transitionend',settled)
      shareRoot?.removeEventListener('scroll',settled,true)
      window.removeEventListener('resize',place)
      window.screen.orientation?.removeEventListener?.('change',turned)
      delete sheet.dataset.movieShareOrigin
      openers.delete(sheet)
      delete sheet.dataset.anchored
      sheet.style.removeProperty('transform-origin')
      sheet.style.removeProperty('--menu-start')
      // Wait until the transport is interactive again. Do not steal focus
      // when a dialog replaces this one or playback ends.
      requestAnimationFrame(()=>{
        if(button.isConnected&&!button.closest('[inert]')&&!document.querySelector('[role=dialog]')&&
          (document.body.dataset.remote==='true'||document.body.classList.contains('tv')))
          button.focus({preventScroll:true})
      })
    }
  },[ref,title,rail])
}

// A quick tap often ends before :active can be painted. Finish it on the
// next frames, keeping button geometry and the remote focus ring fixed.
export function useClickFeedback(){
  useEffect(()=>{
    const pulses=new WeakMap<HTMLElement,Animation>()
    const feedback=(event:MouseEvent)=>{
      if(!(event.target instanceof Element)||reduceMotion()||!smoothMotion())return
      const control=event.target.closest<HTMLButtonElement>('button:not(:disabled)')
      if(!control||!control.animate||control.closest('[inert]')||control.matches('.poster-face,.episode'))return
      pulses.get(control)?.cancel()
      const pulse=control.animate([{opacity:.72},{opacity:1}],{
        duration:Math.round(300*motionScale()),easing:'cubic-bezier(.18,.75,.24,1)'
      })
      pulses.set(control,pulse)
    }
    document.addEventListener('click',rememberButton,true)
    document.addEventListener('click',feedback,true)
    return ()=>{
      document.removeEventListener('click',rememberButton,true)
      document.removeEventListener('click',feedback,true)
    }
  },[])
}

// A shared highlight moves between tabs. Measure the resting button once
// per selection or resize, independently of press animations and scrolling.
export function useSelectionLine(selection:string|number|null){
  return useCallback((row:HTMLDivElement|null)=>{
    if(!row)return
    const button=row.querySelector<HTMLElement>('[aria-pressed=true],[aria-current=page]')
    if(selection==null||!button){delete row.dataset.tracking;return}
    function position(){
      if(!row||!button||!button.offsetWidth)return
      const x=button.offsetLeft, width=button.offsetWidth
      row.style.setProperty('--selection-x',x+'px')
      row.style.setProperty('--selection-y',button.offsetTop+'px')
      row.style.setProperty('--selection-h',button.offsetHeight+'px')
      row.style.setProperty('--selection-scale',String(width/100))
      row.dataset.tracking='true'
      if(x<row.scrollLeft||x+width>row.scrollLeft+row.clientWidth){
        row.scrollTo({left:x+(width-row.clientWidth)/2,behavior:reduceMotion()?'instant':'smooth'})
      }
    }
    position()
    const observer=new ResizeObserver(position)
    observer.observe(row)
    observer.observe(button)
    return ()=>observer.disconnect()
  },[selection])
}

// Keep a native scroll or horizontal rail gesture until a single finger
// decisively pulls down from the top. Cancelled pulls always settle in place.
export function usePullToClose(ref:RefObject<HTMLElement|null>,close:()=>void,handle?:string){
  const dismiss=useRef(close)
  useLayoutEffect(()=>{dismiss.current=close})
  useEffect(()=>{
    const el=ref.current
    if(!el)return
    const sheet=el
    const portrait=matchMedia('(orientation:portrait)')
    let start:{x:number,y:number}|undefined, drag=0, reduced=false
    let exit:Animation|undefined
    function restore(){
      start=undefined
      drag=0
      sheet.removeEventListener('touchmove',move)
      sheet.removeAttribute('data-pulling')
      sheet.style.removeProperty('transform')
    }
    function down(e:TouchEvent){
      restore()
      if(exit||!portrait.matches||e.touches.length!==1||sheet.scrollTop>0)return
      if(!(e.target instanceof Element)||e.target.closest('input,textarea,.episode-list,.seasons,.track-close'))return
      if(handle&&!e.target.closest(handle))return
      reduced=reduceMotion()
      start={x:e.touches[0].clientX,y:e.touches[0].clientY}
      sheet.addEventListener('touchmove',move,{passive:false})
    }
    function move(e:TouchEvent){
      if(!start||e.touches.length!==1)return restore()
      const dx=Math.abs(e.touches[0].clientX-start.x), dy=e.touches[0].clientY-start.y
      if(!drag){
        if(Math.max(dx,Math.abs(dy))<6)return
        if(sheet.scrollTop>0||dy<dx*1.25)return restore()
      }
      if(e.cancelable)e.preventDefault()
      drag=Math.max(0,dy)
      if(reduced)return
      sheet.dataset.pulling='true'
      const travel=drag/(1+drag/(innerHeight*1.8))
      sheet.style.transform='translateY('+travel.toFixed(1)+'px)'
    }
    function up(){
      if(drag<Math.min(86,sheet.clientHeight*.28))return restore()
      if(reduced||!sheet.animate){
        restore()
        dismiss.current()
        return
      }
      exit=sheet.animate([{transform:sheet.style.transform,opacity:1},
        {transform:'translateY(100%)',opacity:.6}],{duration:220*motionScale(),easing:smoothMotion()?'cubic-bezier(.3,0,.58,1)':'ease-out',fill:'forwards'})
      exit.onfinish=()=>{
        exit?.cancel()
        exit=undefined
        restore()
        dismiss.current()
      }
    }
    sheet.addEventListener('touchstart',down,{passive:true})
    sheet.addEventListener('touchend',up)
    sheet.addEventListener('touchcancel',restore)
    portrait.addListener(restore)
    return ()=>{
      exit?.cancel()
      restore()
      sheet.removeEventListener('touchstart',down)
      sheet.removeEventListener('touchend',up)
      sheet.removeEventListener('touchcancel',restore)
      portrait.removeListener(restore)
    }
  },[ref,handle])
}
