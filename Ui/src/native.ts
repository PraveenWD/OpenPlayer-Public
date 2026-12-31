import {constrainPosters,forgetPosters,knownTitle,matchTitle,retryMissingArtwork} from './posters'
import {useSyncExternalStore} from 'react'
import {rememberStreamArt,forgetStreamArt,type StreamArt} from './stream-art'
import {labels,type Summary,type Index} from './genres'

export const reactionKey=(id:number)=>'open-player:title-reaction:'+id
export type Video = {
  id: number; title: string; season: number|null; episode: number|null
  duration: number; position: number; finished: boolean; hidden?:boolean; audioOnly?:boolean; metadataId?:string|null; stream?:boolean; streamed?:boolean; streamBytes?:number
}
export type Row = {current:number; entries:number[]}
type SavedShelf=Summary&{id:number;imdb:string;poster:boolean}
export type Library = {matches?:SavedShelf[]; scenes?:Record<number,number>; items:Video[]; rows:Row[]; shelves:{title:string;rows:number[]}[]}
export type Episode = {season:number; number:number; title:string; summary:string; date:string}
export type Portrait = {index:number; name:string; author:string; licence:string; source:string; terms:string}
export type Details = {
  portraits?:Portrait[]
  id?:string; releaseDate?:string
  description:string; cast:string; rating:string; year:string; genres:string; episodes:Episode[]
  directors?:string; creators?:string; writers?:string; countries?:string; tags?:string
  maturity?:string; advisory?:string; runtime?:string
}
export type Setting = {key:string; label:string; values:string[]; index:number; hint?:string}
export type Group = {name:string; settings:Setting[]}
export type Device = {
  platform:string; tv:boolean; torrent?:boolean; compactMotion?:boolean; pick:boolean; folder:boolean; scan:boolean; pip:boolean; share:boolean
  fullscreen:boolean; scene?:boolean; metadataMatch?:boolean; refreshLibrary?:boolean; clearLibrary?:boolean; inspect?:boolean; subtitleFile?:boolean; stereo:boolean; audioDelay:boolean; audioDelayLimit?:number; clearArtwork?:boolean; frame?:boolean; snapshot?:boolean; moments?:boolean; brightness?:boolean; version:string
}
export type Track = {id:number; name:string; selected:boolean; unsupported?:boolean}
export type StreamKind='audio'|'subtitles'
export type Stream={id:number; name:string; language:string; ad?:boolean; cc?:boolean; atmos?:boolean; file?:boolean}
export type Streams = {
  id:number; width:number; height:number; duration:number
  audio:Stream[]; subtitles:Stream[]; selected:Record<StreamKind,number>
}
export type Playlist={id:number;title:string;looping:boolean;ids:number[]}
export type Playback = {
  localServer?:boolean; torrent?:boolean; buffering?:boolean; openingMessage?:string; mediaId?:number; pictureSize?:number
  listId?:number; sleepSeconds?:number; repeatRange?:[number,number]
  id:number; sharedTitle?:string; audioOnly?:boolean; sample:boolean; state:'loading'|'playing'|'paused'|'ended'|'error'
  time:number; duration:number; volume:number; volumeLimit?:number; lightAvailable?:boolean; brightness?:number; rate:number; boost:boolean; delay:number
  audio_delay:number; seekable:boolean; width:number; height:number; lost:number|null; fps?:number
  video?:Track[]; audio:Track[]; subtitles:Track[]; chapters?:[number,string][]; info:[string,string][]; message?:string
}
export type ChatContent = {kind:'text'|'emoji'|'gif';text:string}
export type ChatEntry = ChatContent & {id:number;device:number}
export type Party = {chat?:boolean;messages?:ChatEntry[];connecting?:boolean; title?:string; role:'host'|'guest'|'off'; room?:string; code?:string|null; members?:number; message?:string; devices?:{id:number;allowed:boolean}[]; deviceId?:number; canControl?:boolean}
export type ServerMedia={id:number;castAt?:number;reviewId?:number;title:string;folder:string;audioOnly:boolean;bytes:number}
export type ServerFolder={id:number;name:string;count:number}
export type LocalServerState={
  castSourceId?:number; syncDevices?:number[]; following?:number|null; senderMuted?:boolean
  role:'host'|'guest'|'off'; room?:string; code?:string|null; members?:number; message?:string
  connecting?:boolean; scanning?:boolean; rooms?:string[]; roomModes?:Record<string,'audio'|'video'>; items?:ServerMedia[]
  episodeReview?:boolean; folders?:ServerFolder[]; pending?:{folder:ServerFolder;items:ServerMedia[]}
  adding?:boolean; devices?:number[]; deviceId?:number; changes?:number
}
export type TorrentFile={id:number;title:string;bytes?:number}
export type HostState = {
  systemMotionOff?:boolean
  genreIndex?:Index
  streamProxy?:{ready:boolean;only?:boolean;error?:string|null}
  torrent?:{peerOption?:boolean;once?:boolean;proxyCompatible?:boolean;token?:number;savedId?:number;pending?:boolean;starting?:boolean;link?:boolean;error?:string;files?:TorrentFile[]}|null
  server?:LocalServerState
  systemDark?:boolean; refreshingLibrary?:boolean; scanningLibrary?:boolean; device?:Device; library:Library; settings:Group[]; facts?:{id:number;detail:Details|null;offline?:boolean;pending?:boolean}
  streams?:Streams|null
  nearby?:{scanning?:boolean;unavailable?:boolean;rooms:string[]}
  licences?:[string,string][]
  video?:Playback|null; notice?:string; party?:Party
  playlists?:Playlist[]
  marks?:{id:number;times:number[]}
  listResult?:{request:number;selected?:number;error?:boolean}
}
type Channel = {postMessage:(payload:string)=>void}
type CueStamp=[number,number]|null
type CueAnswer={id:number;request:number;stamp:CueStamp}
declare global {
  interface Window {
    ipc?:Channel
    OpenPlayer?:Channel
    webkit?:{messageHandlers?:{native?:Channel}}
    playerEvent:(data:Partial<HostState>&{back?:boolean;key?:string;notice?:string;cue?:CueAnswer;streamReview?:number;streamArt?:StreamArt;posterMatch?:{id:number;imdb:string}&Summary})=>void
  }
}

const observers = new Set<()=>void>()
let state:HostState = {library:{items:[],rows:[],shelves:[]},settings:[]}
// Hold the last few verified descriptions across focus changes. The host's
// active lookup slot is not a signal to clear previously rendered cards.
const recent=new Map<number,Details>()
// A cached poster can outlive an interrupted category lookup. Retry only
// visible artwork-only entries, keeping their current image throughout.
const incompleteShelves=new Set<number>()
export const needsCategory=(id:number)=>incompleteShelves.has(id)
const clearMatches=()=>{recent.clear();incompleteShelves.clear();forgetPosters(undefined,true);state.genreIndex=undefined}
// Rehydrate with the first native library snapshot, before React lays out
// any rows. Artwork is read lazily from the device as cards become visible.
function restoreShelves(){
  const saved=state.library.matches
  if(!saved?.length||preference('online')!=='On')return
  const items=new Map(state.library.items.map(item=>[item.id,item]))
  const next=new Map(state.genreIndex)
  let changed=false
  for(const record of saved){
    const {id,imdb,poster}=record
    const item=items.get(id)
    if(!item||item.audioOnly||id<=0||id===2147483647||!/^tt[0-9]{7,12}$/.test(imdb)||
      item.metadataId&&item.metadataId!==imdb)continue
    const known=knownTitle(id)
    if(known&&known!==imdb)continue
    const old=next.get(id)
    if(!old||!old.genres.length&&record.genres&&(!old.imdb||old.imdb===imdb)){
      next.set(id,labels(record,imdb,old))
      changed=true
    }
    if(next.get(id)?.genres.length)incompleteShelves.delete(id)
    if(poster&&!known){
      if(!next.get(id)?.genres.length)incompleteShelves.add(id)
      matchTitle(id,imdb,false)
    }
  }
  if(changed)state.genreIndex=next
}
function offline(){
  clearMatches()
  state={...state,facts:undefined}
  restoreShelves()
}
function classify(id:number,info:Summary,imdb?:string,summaryOnly=false){
  if(!info.year&&!info.genres&&!info.releaseDate)return
  const old=state.genreIndex?.get(id)
  // An abbreviated poster response can arrive after the full title. Don't
  // let its different genre ordering move a verified card to another shelf.
  const next=labels(info,imdb,old)
  if(next.genres.length)incompleteShelves.delete(id)
  if(summaryOnly&&old?.imdb===imdb&&old?.genres.length)next.genres=old.genres
  if(old&&old.imdb===next.imdb&&old.date===next.date&&old.genres.join()===next.genres.join())return
  state.genreIndex=new Map(state.genreIndex).set(id,next)
}
// A confirmed title ID and artwork can arrive before the story or credits.
// Preserve richer verified data across this partial reply, only for the same
// local item, public ID and compatible year. A new match starts from scratch.
function enrich(id:number,detail:Details):Details{
  const old=recent.get(id)
  if(!detail.id||old?.id!==detail.id||(old.year&&detail.year&&old.year!==detail.year))return detail
  const result={...old,...detail}
  for(const field of ['description','cast','rating','year','releaseDate','genres','directors','creators','writers','countries','tags','maturity','advisory','runtime'] as const){
    if(!detail[field]&&old[field])result[field]=old[field]
  }
  if(!detail.episodes?.length)result.episodes=old.episodes||[]
  if(!detail.portraits?.length)result.portraits=old.cast===result.cast?old.portraits:[]
  return result
}
function remember(id:number,detail:Details){
  recent.delete(id)
  recent.set(id,detail.episodes?.length>96?{...detail,episodes:[]}:detail)
  while(recent.size>24)recent.delete(recent.keys().next().value!)
}
// The library only needs changes of title or surface. Clock ticks, decoder
// counters and volume changes belong to the player, even when returning to
// a preserved page. Keep a small, stable snapshot for useSyncExternalStore.
type Surface=Pick<Playback,'id'|'mediaId'|'sample'|'sharedTitle'|'audioOnly'|'duration'|'state'|'torrent'>
let surface:Surface|null=null
function switchSurface(next:Playback|null|undefined){
  if(!next){surface=null;return}
  const {id,mediaId,sample,sharedTitle,audioOnly,duration,torrent}=next
  const status=sample?next.state:'playing'
  if(surface&&surface.id===id&&surface.mediaId===mediaId&&surface.sample===sample&&surface.sharedTitle===sharedTitle&&surface.audioOnly===audioOnly&&
    surface.duration===duration&&surface.state===status&&surface.torrent===torrent)return
  surface={id,mediaId,sample,sharedTitle,audioOnly,duration,torrent,state:status}
}
export function useSurface(){return useSyncExternalStore(subscribe,()=>surface)}
export const castChimeVolume=()=>state.video?.volume??100
let noticeTimer=0
function subscribe(fn:()=>void) {observers.add(fn); return ()=>{observers.delete(fn)}}
function emit() { for (const notify of observers) notify() }
export function useHost<K extends keyof HostState>(key:K) {
  return useSyncExternalStore(subscribe,()=>state[key])
}
export function preference(key:string) {
  const item=state.settings.flatMap(section=>section.settings).find(s=>s.key===key)
  return item?.values[item.index]||''
}

export function send(action:string, args:Record<string,unknown>={}) {
  if(action==='clearArtwork'){forgetPosters();forgetStreamArt()}
  if(action==='forget'&&typeof args.id==='number'){recent.delete(args.id);forgetPosters(args.id);forgetStreamArt(args.id)}
  const channel=window.OpenPlayer || window.ipc || window.webkit?.messageHandlers?.native
  channel?.postMessage(JSON.stringify({action,...args}))
}

// Sync taps take one sample each. Ordinary playback keeps its low update
// frequency. A late reply cannot be applied to another file or a new panel.
let cueRequest=0
const pendingCues=new Map<number,(answer?:CueAnswer)=>void>()
export function sampleCue(id:number,receive:(stamp:CueStamp)=>void) {
  const request=++cueRequest
  const cancel=()=>{pendingCues.delete(request);window.clearTimeout(timer)}
  const timer=window.setTimeout(()=>pendingCues.get(request)?.(),1500)
  pendingCues.set(request,answer=>{
    cancel()
    const point=answer?.stamp
    receive(answer?.id===id&&state.video?.id===id&&state.video.state==='playing'&&
      point&&Number.isSafeInteger(point[0])&&point[0]>=0&&Number.isSafeInteger(point[1])?point:null)
  })
  send('cue',{id,value:request})
  return cancel
}

window.playerEvent = ({key,back,cue,posterMatch,streamReview,streamArt,...patch})=>{
  if(streamReview&&(!state.video||state.video.sample)&&state.library.items.some(v=>v.stream&&v.id===streamReview))reviewStream(streamReview)
  if(streamArt&&state.library.items.some(v=>v.id===streamArt.id&&v.stream))rememberStreamArt(streamArt,preference('low')==='On')
  if(cue)pendingCues.get(cue.request)?.(cue)
  if (back || key) {
    const event=new KeyboardEvent('keydown',{bubbles:true,cancelable:true,key:back?'Escape':key})
    ;(document.activeElement||document.body).dispatchEvent(event)
  }
  if (!posterMatch && !Object.keys(patch).length) return
  if (patch.notice) {
    window.clearTimeout(noticeTimer)
    noticeTimer=window.setTimeout(()=>{state={...state,notice:undefined};emit()},3600)
  }
  if('video' in patch)switchSurface(patch.video)
  const refreshed=state.refreshingLibrary&&patch.refreshingLibrary===false
  const leftSurface=!!state.video&&'video' in patch&&!patch.video
  const reachedEnd=patch.video?.state==='ended'&&state.video?.state!=='ended'
  if(patch.library&&state.library.items.length){
    // A corrected match can change the art for an entire season. Evict only
    // those public images, leaving local frames and the other titles alone.
    const now=new Map(patch.library.items.map(item=>[item.id,item]))
    const index=state.genreIndex&&new Map(state.genreIndex)
    for(const before of state.library.items){
      const next=now.get(before.id)
      const same=next?.title===before.title
      if(!same){
        try{localStorage.removeItem(reactionKey(before.id))}catch{/* Storage can be disabled. */}
      }
      if(before.stream&&(!same||!next?.stream))forgetStreamArt(before.id)
      if(same&&(next.metadataId||null)===(before.metadataId||null))continue
      index?.delete(before.id)
      incompleteShelves.delete(before.id)
      recent.delete(before.id)
      forgetPosters(before.id,same)
      if(state.facts?.id===before.id)state.facts=undefined
    }
    if(index&&state.genreIndex?.size!==index.size)state.genreIndex=index
  }
  const previous=state.facts
  const allowed=preference('online')==='On'
  state={...state,...patch}
  if(patch.settings){
    constrainPosters(preference('low')==='On')
    if(preference('low')==='On')forgetStreamArt()
    if(preference('online')!=='On'){
      clearMatches()
      state.facts=undefined
      if(allowed)state.library={...state.library,matches:undefined}
    }
  }
  if(patch.library||patch.settings&&!allowed)restoreShelves()
  // Shelf labels and release dates never replace
  // the foreground synopsis or grant artwork to a removed title or LAN guest.
  if(posterMatch&&preference('online')==='On'&&navigator.onLine&&
    state.library.items.some(v=>v.id===posterMatch.id&&v.id!==2147483647&&!v.audioOnly&&(!v.metadataId||v.metadataId===posterMatch.imdb))){
    incompleteShelves.delete(posterMatch.id)
    classify(posterMatch.id,posterMatch,posterMatch.imdb,true)
    matchTitle(posterMatch.id,posterMatch.imdb)
  }
  if('facts' in patch){
    const facts=patch.facts
    if(facts?.offline||!navigator.onLine||preference('online')!=='On'){
      offline()
    }else if(!facts){
      // Releasing the foreground lookup is independent of every matched
      // card. Drop only transient details that have no verified title ID.
      if(previous&&!previous.detail?.id&&!knownTitle(previous.id))recent.delete(previous.id)
      state.facts=undefined
    }else if(facts.id===previous?.id&&!facts.detail&&!facts.pending&&!knownTitle(facts.id)){
      recent.delete(facts.id)
    }else if(facts.detail){
      const item=state.library.items.find(v=>v.id===facts.id)
      if(!item||item.audioOnly||item.id===2147483647||item.metadataId&&item.metadataId!==facts.detail.id)state.facts=previous
      else {
        const detail=enrich(facts.id,facts.detail)
        state.facts={...facts,detail}
        classify(facts.id,detail,detail.id)
        remember(facts.id,detail)
        if(detail.id)matchTitle(facts.id,detail.id)
      }
    }
  }
  emit()
  if(refreshed)requestAnimationFrame(retryMissingArtwork)
  // Hosts may decline an uncached frame to reserve the decoder for a preview.
  // Retry those local frames just once, after the native surface is released.
  if(leftSurface||reachedEnd)requestAnimationFrame(()=>{
    if(state.video&&state.video.state!=='ended')return
    for(const img of document.querySelectorAll<HTMLImageElement>('img[data-deferred]')){
      delete img.dataset.deferred
      if(img.dataset.file?.startsWith('./art/'))img.src=img.dataset.file
    }
  })
}
window.addEventListener('offline',()=>{offline();emit()})
// Render attribution only inside the existing licence viewer, from the same
// bounded title cache. No additional request, file path or viewing log.
function castNotices(){
  const sources=new Map<string,string>()
  for(const title of recent.values()){
    for(const p of title.portraits||[]){
      sources.set(p.source,p.name+' · '+p.author+'\n'+p.licence+'\n'+p.source+'\n'+p.terms)
    }
  }
  return sources.size?'Wikimedia Commons · Photos cropped to circles\n\n'+[...sources.values()].join('\n\n'):''
}
export function useCastNotices(){
  return useSyncExternalStore(subscribe,castNotices)
}
export function useArtworkId(id:number){
  return useSyncExternalStore(subscribe,()=>knownTitle(id))
}
export const deferArtwork=()=>!!state.video&&state.video.state!=='ended'
export const inProgress=(v:Video)=>!v.finished&&v.position>0&&v.duration>0
export function clock(time:number) {
  const seconds=Math.floor(Math.max(0,time)/1000)
  const pad=(n:number)=>('0'+n).slice(-2)
  const min=Math.floor(seconds/60)
  return (min>=60?Math.floor(min/60)+':'+pad(min%60):min)+':'+pad(seconds%60)
}
export function duration(ms:number){
  if(!ms) return ''
  const m=Math.ceil(ms/60000)
  return m<60 ? m+' min' : Math.floor(m/60)+'h'+(m%60?' '+m%60+'m':'')
}
export function code(v:Video){
  return v.audioOnly?'Audio':v.episode==null?'Movie':'S'+v.season+' E'+v.episode
}
export function summary(v:Video,count:number) {
  return [code(v),v.episode!=null?count+(count===1?' episode':' episodes'):'',duration(v.duration)].filter(Boolean).join('    •    ')
}
export function reviewStream(id:number,restart=false){
  window.dispatchEvent(new CustomEvent('request-stream',{detail:{id,restart}}))
}
export function play(v:Video,mode:'play'|'restart'='play'){
  if(v.stream){reviewStream(v.id,mode==='restart');return}
  send(mode,{id:v.id})
}
export function progress(v:Video){return Math.max(0,Math.min(100,v.position*100/Math.max(1,v.duration)))}
export function useFacts(id?:number) {
  // A metadata update for one item should not repaint the entire rail.
  return useSyncExternalStore(subscribe,()=>!id?null:
    (state.facts?.id===id&&state.facts.detail)||recent.get(id)||null)
}
