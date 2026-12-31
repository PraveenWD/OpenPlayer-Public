import {useSyncExternalStore} from 'react'

// These frames are local to this WebView. They never enter the disk-backed
// public poster cache, a URL query, or a new request to the stream.
export type StreamArt={id:number; mime:'image/png'|'image/jpeg'; body:string}
const frames=new Map<number,string>()
const listeners=new Set<()=>void>()
const subscribe=(notify:()=>void)=>{listeners.add(notify);return ()=>{listeners.delete(notify)}}

export function forgetStreamArt(id?:number){
  for(const [key,url] of frames){
    if(id!=null&&id!==key)continue
    URL.revokeObjectURL(url)
    frames.delete(key)
  }
  listeners.forEach(fn=>fn())
}

export function rememberStreamArt({id,mime,body}:StreamArt,compact=false){
  if(frames.has(id)||!body||body.length>820000||!['image/jpeg','image/png'].includes(mime))return
  try{
    const raw=atob(body)
    const bytes=new Uint8Array(raw.length)
    for(let i=0;i<bytes.length;i++)bytes[i]=raw.charCodeAt(i)
    const url=URL.createObjectURL(new Blob([bytes],{type:mime}))
    while(frames.size>=(compact?2:10))forgetStreamArt(frames.keys().next().value)
    frames.set(id,url)
    listeners.forEach(fn=>fn())
  }catch{/* A bad frame should leave the poster placeholder in place. */}
}

export function StreamPoster({id,others}:{id:number;others?:number[]}){
  const url=useSyncExternalStore(subscribe,()=>frames.get(id)||frames.get(others?.find(n=>frames.has(n))||0))
  if(!url)return null
  return <img key={url} alt="" draggable={false} decoding="async" className="art stream-still" src={url}
    onLoad={event=>event.currentTarget.classList.add('loaded')}
    onError={event=>{event.currentTarget.hidden=true}}/>
}
