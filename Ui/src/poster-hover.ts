import {motionScale,reduceMotion,smoothMotion} from './motion'

// The slots are fixed. Set the final box once, then move its painted edges
// together on the compositor. On reversal, start at the last visible edges.
type Box={x:number;width:number}
type Move={node:HTMLElement;from:Box;to:Box;full:number;high:number}
const running=new WeakMap<HTMLElement,Animation[]>()
let current:{card:HTMLElement;row:HTMLElement;dispose:(next?:HTMLElement)=>void}|undefined
let leave=0

function stopMotion(node:HTMLElement){
  for(const a of running.get(node)||[])a.cancel()
  running.delete(node)
  delete node.dataset.resizing
}

function animate({node,from,to,full,high}:Move,timing:KeyframeAnimationOptions|null){
  stopMotion(node)
  node.style.transform=to.x?'translateX('+to.x+'px)':''
  if(!node.classList.contains('all-card'))node.style.width=to.width===full?'':to.width+'px'
  if(!timing||!node.isConnected)return
  const tx=(b:Box)=>'translateX('+b.x+'px) scaleX('+b.width/to.width+')'
  const slide=node.animate([{transform:tx(from)},{transform:tx(to)}],timing)
  const effects=[slide]
  if(Math.abs(from.width-to.width)>.02){
    // Keep images at their original aspect ratio and labels/buttons at their
    // native size without laying out text on every animation frame.
    node.dataset.resizing=''
    const widths=Array.from({length:9},(_,i)=>from.width+(to.width-from.width)*i/8)
    const fixed=widths.map(w=>({scale:String(to.width/w)+' 1'}))
    for(const el of node.querySelectorAll<HTMLElement>('.poster-copy,.poster-actions,.stream-mark,.hide-watching,.audio-cover')){
      effects.push(el.animate(fixed,timing))
    }
    for(const img of node.querySelectorAll<HTMLImageElement>('.poster-surface>img.loaded:not([hidden])')){
      if(!img.naturalHeight||!img.naturalWidth)continue
      const cover=high*img.naturalWidth/img.naturalHeight
      const frames=widths.map(w=>({transform:'scale('+Math.max(1,cover/w)+','+Math.max(1,w/cover)+')'}))
      effects.push(img.animate(frames,timing))
    }
  }
  running.set(node,effects)
  slide.onfinish=()=>{
    if(running.get(node)!==effects)return
    running.delete(node)
    delete node.dataset.resizing
  }
}

function position(cells:HTMLElement[],index=-1,left=0,right=0,motion=true){
  const moves:Move[]=[]
  const timing=!motion||reduceMotion()?null:{duration:310*motionScale(),easing:smoothMotion()?'cubic-bezier(.22,.68,.26,1)':'ease-out'}
  // Finish all measurements before any writes. Every neighbour on the same
  // side travels the same distance, including interrupted moves.
  for(const [i,cell] of cells.entries()){
    const all=cell.classList.contains('all-card')
    const node=all?cell:cell.firstElementChild as HTMLElement|null
    if(!node)continue
    const slot=cell.getBoundingClientRect()
    if(!slot.width)continue
    const rect=node.getBoundingClientRect()
    const x=i<=index?-left:right
    const width=slot.width+(i===index?left+right:0)
    const transform=all?getComputedStyle(node).transform:'none'
    const offset=all?transform==='none'?0:new DOMMatrixReadOnly(transform).m41:rect.left-slot.left
    if(!running.has(node)&&Math.abs(x-offset)<.02&&Math.abs(width-rect.width)<.02)continue
    const from={x:offset,width:rect.width}
    moves.push({node,from,to:{x,width},full:slot.width,high:slot.height})
  }
  // Move the entire strip on the same clock. Skipping hidden neighbours
  // creates a seam when scrolling into the next card mid-transition.
  for(const move of moves)animate(move,timing)
}

// A live shelf refresh can reuse a keyed DOM card in a different slot.
// Its old transform is relative to the old slot, not its new neighbour.
// Reset before painting the changed order instead of animating from stale boxes.
export function resetPosterRow(row:HTMLElement){
  if(current?.row===row)current.dispose()
  snapPosterRow(row)
}
function snapPosterRow(row:HTMLElement){
  for(const cell of row.children){
    const all=cell.classList.contains('all-card')
    const node=all?cell:cell.firstElementChild
    if(!(node instanceof HTMLElement))continue
    stopMotion(node)
    node.style.removeProperty('transform')
    if(!all)node.style.removeProperty('width')
    delete node.dataset.expanded
    delete node.dataset.posterArt
  }
}

export function closePoster(card:HTMLElement,bridge=false){
  if(current?.card!==card)return
  window.clearTimeout(leave)
  // Do not start closing the whole row in the narrow gap between neighbours.
  if(bridge)leave=window.setTimeout(()=>closePoster(card),74)
  else current.dispose()
}

export function showPoster(card:HTMLElement){
  if(!matchMedia('(hover:hover) and (orientation:landscape)').matches)return
  window.clearTimeout(leave)
  if(current?.card===card)return
  const slot=card.parentElement!
  const row=slot.parentElement!
  const rail=row.closest<HTMLElement>('.scroller')
  const stableGaps=!!row.closest('[data-rail="Continue Watching"]')
  const nav=card.closest('.app')?.querySelector('.navbar')
  const actions=card.querySelector<HTMLElement>('.poster-actions')!
  const title=card.querySelector<HTMLElement>('.poster-copy strong')!
  const progress=card.querySelector<HTMLElement>('.poster-copy span')
  const image=card.querySelector('.matched-art.loaded:not([hidden])')||card.querySelector('.art.loaded:not([hidden])')

  let line:HTMLElement[]=[]
  let previous=''
  function reset(next?:HTMLElement){
    if(!next||!line.includes(next))position(line)
    line=[]
    previous=''
    delete card.dataset.expanded
    delete card.dataset.posterArt
  }
  function layout(motion=true){
    const box=slot.getBoundingClientRect()
    const limit=(rail||row).getBoundingClientRect()
    const top=Math.max(nav?.getBoundingClientRect().bottom||0,box.top)
    const bottom=Math.min(innerHeight,box.bottom)
    const visible=bottom-top
    const label=2*parseFloat(getComputedStyle(title).lineHeight)+(progress?.offsetHeight||0)
    const height=actions.offsetHeight
    if(box.left<Math.max(0,limit.left)-1||box.right>Math.min(innerWidth,limit.right)+1||
       visible*.93<height+label+18||!matchMedia('(orientation:landscape)').matches){
      if(current?.card!==card)current?.dispose()
      reset()
      return
    }
    const y=slot.offsetTop
    const cells=[slot]
    for(let el=slot.previousElementSibling;el instanceof HTMLElement&&el.offsetTop===y;el=el.previousElementSibling)cells.unshift(el)
    const index=cells.length-1
    for(let el=slot.nextElementSibling;el instanceof HTMLElement&&el.offsetTop===y;el=el.nextElementSibling)cells.push(el)
    const inset=rail?parseFloat(getComputedStyle(rail).paddingLeft):0
    const left=Math.max(0,box.left-Math.max(0,limit.left)-inset)
    const right=Math.max(0,Math.min(innerWidth,limit.right)-inset-box.right)
    const extra=Math.min(box.width*.8,left+right)
    let preferred=extra/2
    if(rail){
      if(rail.scrollLeft<1)preferred=0
      else if(rail.scrollLeft+rail.clientWidth>=rail.scrollWidth-1)preferred=extra
    }
    const growLeft=Math.min(left,Math.max(preferred,extra-right))
    // Keep the action labels clear of the inset watch-progress track.
    const floor=Math.max(box.bottom-bottom+visible*.07,card.querySelector('.progress')?box.height*.05+10:0)
    const geometry=[box.width,growLeft,extra,index].join('/')
    if(current?.card!==card)current?.dispose(slot)
    if(line.length!==cells.length||line.some((el,i)=>el!==cells[i]))reset()
    if(previous!==geometry){
      position(cells,index,growLeft,extra-growLeft,motion)
      previous=geometry
    }
    line=cells
    card.style.setProperty('--poster-floor',floor+'px')
    card.style.setProperty('--copy-shift',box.height*.12-floor-height-10+'px')
    if(image&&!image.classList.contains('matched-art'))card.dataset.posterArt='local'
    card.dataset.expanded=''
  }
  let frame=0
  function schedule(){
    if(!frame)frame=requestAnimationFrame(()=>{frame=0;layout()})
  }
  // Slot dimensions change before the old compositor animation has ended.
  // Rebase the whole watched row on the new boxes without a second animation.
  const measure=()=>[innerWidth,innerHeight,slot.offsetWidth,slot.offsetHeight,rail?.clientWidth].join('/')
  let dimensions=stableGaps?measure():''
  let closing=false
  function resize(){
    if(!stableGaps){schedule();return}
    const next=measure()
    if(next===dimensions||(!closing&&current?.card!==card))return
    dimensions=next
    if(closing){
      if(current?.row!==row)snapPosterRow(row)
      stopWatchingSize()
      return
    }
    cancelAnimationFrame(frame)
    frame=0
    snapPosterRow(row)
    line=[]
    previous=''
    layout(false)
  }
  const sizes=stableGaps?new ResizeObserver(resize):null
  const changes=new MutationObserver(schedule)
  function blur(){dispose()}
  function stopWatchingSize(){
    closing=false
    sizes?.disconnect()
    window.removeEventListener('resize',resize)
  }
  function dispose(next?:HTMLElement){
    changes.disconnect()
    cancelAnimationFrame(frame)
    window.clearTimeout(leave)
    window.removeEventListener('blur',blur)
    document.removeEventListener('scroll',schedule,true)
    const cells=line
    reset(next)
    current=undefined
    // Pointer exit can still be in motion when a maximized window is restored.
    // Keep guarding the row until the last outgoing animation has really ended.
    const settling=stableGaps&&!next?cells.flatMap(cell=>{
      const node=cell.classList.contains('all-card')?cell:cell.firstElementChild
      return node instanceof HTMLElement?running.get(node)||[]:[]
    }):[]
    if(settling.length){
      closing=true
      void Promise.all(settling.map(animation=>animation.finished.catch(()=>{}))).then(stopWatchingSize)
    }else stopWatchingSize()
  }
  layout()
  current={card,row,dispose}
  changes.observe(row,{childList:true})
  sizes?.observe(slot)
  if(rail)sizes?.observe(rail)
  window.addEventListener('resize',resize)
  window.addEventListener('blur',blur)
  document.addEventListener('scroll',schedule,true)
}
