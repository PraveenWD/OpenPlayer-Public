import {useLayoutEffect,useRef,useState} from 'react'
import {Icon} from './icons'

// A remote or a mouse can page through long lists without dragging. For
// paired tracks each column stops at its own end, keeping both reachable.
export function MenuPages(){
  const bar=useRef<HTMLSpanElement>(null)
  const [edges,setEdges]=useState(0)
  const lists=()=>{
    const menu=bar.current?.closest('[role=dialog]')
    const tracks=Array.from(menu?.querySelectorAll<HTMLElement>('.language-column')||[])
    const content=menu?.querySelector<HTMLElement>('.panel-content')
    return tracks.length?tracks:content?[content]:[]
  }
  function turn(direction:number){
    for(const list of lists()){
      // Overlap by one control so a partial row always appears in full.
      const overlap=Math.min(list.clientHeight/2,58)
      list.scrollTop+=direction*(list.clientHeight-overlap)
    }
  }
  useLayoutEffect(()=>{
    const menu=bar.current?.closest('[role=dialog]')
    if(!menu)return
    const measure=()=>{
      let value=0
      for(const list of lists()){
        if(!list.clientHeight)continue
        if(list.scrollTop>1)value|=1
        if(list.scrollHeight-list.clientHeight-list.scrollTop>1)value|=2
      }
      setEdges(value)
    }
    const resize=new ResizeObserver(measure)
    const observe=()=>{
      resize.disconnect()
      for(const list of lists()){
        resize.observe(list)
        for(const child of Array.from(list.children))resize.observe(child)
      }
      measure()
    }
    const change=new MutationObserver(observe)
    change.observe(menu,{childList:true,subtree:true})
    menu.addEventListener('scroll',measure,true)
    observe()
    return ()=>{
      resize.disconnect()
      change.disconnect()
      menu.removeEventListener('scroll',measure,true)
    }
  },[])
  return <span className="menu-pages" ref={bar} hidden={!edges}>
    {!!edges&&<>
      <button type="button" aria-label="Previous page" aria-disabled={!(edges&1)}
        onClick={()=>turn(-1)}><Icon name="back" size={17}/></button>
      <button type="button" aria-label="Next page" aria-disabled={!(edges&2)}
        onClick={()=>turn(1)}><Icon name="right" size={17}/></button>
    </>}
  </span>
}
