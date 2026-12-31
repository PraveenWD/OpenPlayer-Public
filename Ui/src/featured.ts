import {useEffect,useMemo,useState} from 'react'
import type {BrowseKey} from './browse-order'
import {preference,useFacts,useHost,useArtworkId,type Row,type Video} from './native'
import {preparePoster,knownTitle} from './posters'

type Choice={key:BrowseKey;id:number;match?:string}

// Keep one interactive banner. Only its pending replacement can fetch
// details, and late results cannot move the selection after a second swipe.
export function useFeatured(ordered:Row[],keys:BrowseKey[],items:Video[],active:boolean){
  const index=useHost('genreIndex')
  const online=preference('online')==='On'
  const [shown,show]=useState<Choice>()
  const [request,select]=useState<Choice>()
  const [miss,skip]=useState<number>()
  // Use the last click even after its image times out. Otherwise one
  // unavailable poster would trap the Next arrow on the same title.
  const [cursor,position]=useState<BrowseKey>()
  const options=useMemo(()=>{
    const choices:Choice[]=[]
    for(const [i,row] of ordered.entries()){
      const video=items[row.current]
      if(video.audioOnly)continue
      // The Movies and Shows grids always retain unmatched streams. Only a
      // verified movie can become a Home feature, and never via a preview.
      const match=video.stream&&online?(index?.get(video.id)?.imdb||video.metadataId||knownTitle(video.id)):undefined
      if(!video.stream||match)choices.push({key:keys[i],id:video.id,match})
    }
    return choices
  },[ordered,keys,items,online,index])
  const first=options.find(v=>!v.match)
  const current=options.find(v=>v.key===shown?.key&&(!v.match||v.id===shown?.id&&v.match===shown?.match))
  const visible=useFacts(current?.id)
  const selected=current&&(!current.match||visible?.id===current.match)?current:first
  const candidate=request?options.find(v=>v.key===request.key&&v.id===request.id):
    !selected&&options[0]?.id!==miss?options[0]:undefined
  const pending=active?candidate:undefined
  const key=pending?.key
  const expected=pending?.match
  const id=pending?.id
  const detail=useFacts(id)
  const match=useArtworkId(id||0)
  const result=useHost('facts')
  const isStream=!!expected
  const ready=!!(detail?.id&&match===detail.id&&(!expected||match===expected)&&
    (detail.description||detail.cast||detail.genres)&&!(result?.id===id&&result?.pending))
  const noMatch=result?.id===id&&!result?.pending&&!result?.detail
  const portrait=matchMedia('(orientation:portrait)').matches
  const role=portrait?'poster':'backdrop'
  useEffect(()=>{
    if(request&&!pending)select(undefined)
  },[request,pending])
  useEffect(()=>{
    if(key==null||!id)return
    let live=true
    const finish=(display:boolean)=>{
      if(!live)return
      live=false
      if(display)show({key,id,match:expected})
      else skip(id)
      select(undefined)
    }
    const root='./matched/'+id+'/'
    // Never hold a local title hostage to an offline lookup. A stream,
    // however, needs a decoded poster and actual details, even on timeout.
    const local=()=>preparePoster('./art/'+id+'/'+(portrait?'portrait':'hero')).then(finish)
    const limit=window.setTimeout(()=>finish(false),5000)
    const fallback=window.setTimeout(()=>{
      if(live&&!isStream&&!ready)void local()
    },3800)
    let allowText=0
    if(ready){
      const hero=preparePoster(root+role)
      const poster=isStream&&!portrait?preparePoster(root+'poster'):hero
      // A provider may have no title treatment. Allow the text title in
      // that case and avoid holding the banner for a slow optional logo.
      const logo=preparePoster(root+'logo')
      const optional=new Promise<void>(done=>{allowText=window.setTimeout(done,450)})
      void Promise.all([hero,isStream?poster:true,Promise.race([logo,optional])]).then(([wide,card])=>{
        if(!live)return
        if(isStream)finish(card)
        else if(wide)finish(true)
        else local()
      })
    }else if(noMatch||!navigator.onLine){
      if(isStream)finish(false)
      else local()
    }
    return ()=>{
      live=false
      for(const timer of [limit,fallback,allowText])window.clearTimeout(timer)
    }
  },[key,id,expected,ready,isStream,noMatch,portrait,role,match])
  function choose(delta:number){
    if(options.length<2)return
    const currentIndex=options.findIndex(v=>v.key===(cursor??selected?.key))
    const next=options[(currentIndex+delta+options.length)%options.length]
    position(next.key)
    if(next.key===selected?.key){select(undefined);return}
    if(!online){show(next);select(undefined)}
    else select(next)
  }
  return {
    row:selected?ordered[keys.indexOf(selected.key)]:undefined,
    nextId:id,choose,canChoose:options.length>1,
    reset:()=>{select(undefined);show(undefined);skip(undefined);position(undefined)}
  }
}
