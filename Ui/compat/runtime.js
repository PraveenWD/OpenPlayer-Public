// Loaded only by the bundled Android compatibility interface.
;(()=>{
  const root=document.documentElement
  function add(object,key,value){
    if(!(key in object))Object.defineProperty(object,key,{value,configurable:true,writable:true})
  }
  add(Array.prototype,'flat',function(){return [].concat(...this)})
  add(Array.prototype,'flatMap',function(fn,scope){return this.map(fn,scope).flat()})
  add(String.prototype,'replaceAll',function(pattern,replacement){return this.split(pattern).join(replacement)})
  add(String.prototype,'padStart',function(width,fill=' '){
    if(!fill||this.length>=width)return String(this)
    return fill.repeat(Math.ceil((width-this.length)/fill.length)).slice(0,width-this.length)+this
  })
  add(Object,'getOwnPropertyDescriptors',value=>{
    const result=Object.create(null)
    for(const key of Reflect.ownKeys(Object(value)))result[key]=Object.getOwnPropertyDescriptor(value,key)
    return result
  })
  add(Object,'values',value=>Object.keys(value).map(key=>value[key]))
  add(Object,'entries',value=>Object.keys(value).map(key=>[key,value[key]]))
  add(NodeList.prototype,'forEach',Array.prototype.forEach)
  add(Promise.prototype,'finally',function(done){
    return this.then(v=>Promise.resolve(done()).then(()=>v),err=>Promise.resolve(done()).then(()=>{throw err}))
  })
  if(!('isConnected' in Node.prototype))Object.defineProperty(Node.prototype,'isConnected',{get(){return root.contains(this)}})
  add(Element.prototype,'replaceChildren',function(...children){this.textContent='';for(const node of children)this.appendChild(node)})
  add(Element.prototype,'append',function(...children){for(const node of children)this.appendChild(node)})
  add(Element.prototype,'scrollTo',function(value,y){
    const pos=typeof value==='object'?value:{left:value,top:y}
    if(pos.left!=null)this.scrollLeft=pos.left
    if(pos.top!=null)this.scrollTop=pos.top
  })
  add(Element.prototype,'scrollBy',function(value,y){
    const pos=typeof value==='object'?value:{left:value,top:y}
    this.scrollLeft+=pos.left||0;this.scrollTop+=pos.top||0
  })
  if(!('searchParams' in URL.prototype)&&window.URLSearchParams)
    Object.defineProperty(URL.prototype,'searchParams',{get(){return new URLSearchParams(this.search)}})
  if(!window.AbortController)window.AbortController=class{
    constructor(){this.signal=document.createDocumentFragment();this.signal.aborted=false}
    abort(){this.signal.aborted=true;this.signal.dispatchEvent(new Event('abort'))}
  }

  const sizes=VIEWPORT_LENGTHS
  function measure(){
    const units={px:1,rem:parseFloat(getComputedStyle(root).fontSize)||14,
      vw:innerWidth/100,vh:innerHeight/100,vmin:Math.min(innerHeight,innerWidth)/100,vmax:Math.max(innerHeight,innerWidth)/100}
    sizes.forEach(([kind,...args],i)=>{
      const values=args.map(([n,u])=>n*units[u])
      const px=kind==='clamp'?Math.max(values[0],Math.min(values[1],values[2])):Math[kind](...values)
      root.style.setProperty('--v'+i,px+'px')
    })
  }
  measure()
  window.addEventListener('resize',measure)
  // Chromium 52 has no sticky positioning. Keep the Settings search box
  // below the header while scrolling and return to the first result on input.
  if(!CSS.supports('position','sticky')){
    document.addEventListener('scroll',event=>{
      const list=event.target,search=list.firstElementChild
      if(search&&search.classList.contains('setting-search'))
        search.style.transform='translateY('+list.scrollTop+'px)'
    },true)
    document.addEventListener('input',event=>{
      const search=event.target.closest('.setting-search')
      if(search){
        search.style.transform=''
        search.parentElement.scrollTop=0
      }
    },true)
  }
  // One shared, event-driven observer for old engines, with no idle timer.
  const observers=new Set()
  let pending=0
  const update=()=>{
    if(!pending&&observers.size)pending=requestAnimationFrame(()=>{
      pending=0
      observers.forEach(w=>w.check())
    })
  }
  if(!window.ResizeObserver||!window.IntersectionObserver){
    window.addEventListener('resize',update)
    document.addEventListener('scroll',update,true)
    document.addEventListener('load',update,true)
    document.addEventListener('transitionend',update,true)
    new MutationObserver(update).observe(root,{childList:true,subtree:true})
  }
  class Watcher{
    constructor(callback){this.callback=callback;this.targets=new Map()}
    observe(target){this.targets.set(target,null);observers.add(this);update()}
    unobserve(target){this.targets.delete(target);if(!this.targets.size)observers.delete(this)}
    disconnect(){observers.delete(this);this.targets.clear()}
    check(){
      const changes=[]
      this.targets.forEach((last,target)=>{
        const rect=target.getBoundingClientRect()
        if(this.visible){
          const active=this.visible(rect)
          if(active!==last)changes.push({target,isIntersecting:active,boundingClientRect:rect,intersectionRatio:active?1:0})
          this.targets.set(target,active)
        }else{
          const size=rect.width+','+rect.height
          if(size!==last)changes.push({target,contentRect:rect})
          this.targets.set(target,size)
        }
      })
      if(changes.length)this.callback(changes,this)
    }
  }
  add(window,'ResizeObserver',Watcher)
  // Chromium 52 shipped IntersectionObserver without isIntersecting.
  if(!window.IntersectionObserver||!window.IntersectionObserverEntry||!('isIntersecting' in IntersectionObserverEntry.prototype)){
    window.IntersectionObserver=class extends Watcher{
      constructor(callback,options={}){
        super(callback)
        const margins=(options.rootMargin||'0px').split(' ').map(x=>parseInt(x,10)||0)
        const y=margins[0],x=margins.length>1?margins[1]:y
        this.visible=rect=>{
          const area=options.root?options.root.getBoundingClientRect():{left:0,top:0,right:innerWidth,bottom:innerHeight}
          return rect.width>0&&rect.height>0&&rect.top<area.bottom+y&&rect.bottom>area.top-y&&
            rect.left<area.right+x&&rect.right>area.left-x
        }
      }
    }
  }
  if(!window.PointerEvent){
    const captures=new Map()
    add(Element.prototype,'setPointerCapture',function(id){captures.set(id,this)})
    add(Element.prototype,'hasPointerCapture',function(id){return captures.get(id)===this})
    add(Element.prototype,'releasePointerCapture',function(id){captures.delete(id)})
    for(const [event,type] of [['touchstart','pointerdown'],['touchmove','pointermove'],['touchend','pointerup'],['touchcancel','pointercancel']]){
      document.addEventListener(event,input=>{
        for(let n=0;n<input.changedTouches.length;n++){
          const touch=input.changedTouches[n],id=touch.identifier+2
          const target=captures.get(id)||touch.target
          const pointer=new MouseEvent(type,{bubbles:true,cancelable:true,clientX:touch.clientX,clientY:touch.clientY,
            buttons:type==='pointerdown'||type==='pointermove'?1:0})
          Object.defineProperties(pointer,{pointerId:{value:id},pointerType:{value:'touch'},isPrimary:{value:n===0}})
          if(!target.dispatchEvent(pointer)&&input.cancelable)input.preventDefault()
          if(type==='pointerup'||type==='pointercancel')captures.delete(id)
        }
      },true)
    }
  }
})()
