import {LoadingStatus} from './loading'
import {createContext,useContext,useLayoutEffect,useEffect,useRef,useState} from 'react'
import {castChimeVolume,clock,code,play,progress,send,useHost,type LocalServerState,type Video} from './native'
import {Icon} from './icons'
import {Art,SeasonTabs} from './library'
import {episodeAvailability,localEpisodeGroups,seasonEpisodeCounts} from './local-episodes'
import {motionScale,reduceMotion,smoothMotion} from './motion'
import './cast.css'

export function castMedia(server?:LocalServerState){
  const items=server?.items
  return items?.length===1&&items[0].castAt!=null?items[0]:undefined
}

// Prepare only from a user gesture. Never open a remote audio source or
// change device volume. A blocked or unavailable Web Audio API is silent.
let chime:AudioContext|null=null
let expiry=0
function releaseChime(){
  clearTimeout(expiry)
  if(chime)void chime.close().catch(()=>{})
  chime=null
}
export function prepareChime(){
  releaseChime()
  try{
    chime=new AudioContext()
    void chime.resume().catch(()=>{})
    expiry=window.setTimeout(releaseChime,300000)
  }catch{releaseChime()}
}
function playChime(audio:AudioContext,volume:number){
  if(audio.state!=='running'||volume<=0)return
  const start=audio.currentTime+.02
  for(const [i,hz] of [440,659.255,880].entries()){
    const at=start+i*.086
    const tone=audio.createOscillator(),level=audio.createGain()
    tone.frequency.value=hz
    level.gain.setValueAtTime(0,at)
    level.gain.linearRampToValueAtTime((.043-i*.006)*Math.min(volume/100,1),at+.028)
    level.gain.exponentialRampToValueAtTime(.0001,at+.49)
    tone.connect(level);level.connect(audio.destination)
    tone.start(at);tone.stop(at+.5)
  }
}

// The sender can close the pairing sheet while a receiver enters the code.
// Give feedback only on the transition to a connected, single-title Cast.
export function CastFeedback({server}:{server?:LocalServerState}){
  const paired=!!server&&!!castMedia(server)&&!server.connecting&&
    (server.role==='guest'||server.role==='host'&&!!(server.members||server.devices?.length))
  const session=paired?server.role+'/'+server.room:''
  const last=useRef(session)
  const [glow,setGlow]=useState(false)
  useEffect(()=>{
    if(!server?.connecting&&(server?.role==='off'||!castMedia(server)))releaseChime()
  },[server])
  useEffect(()=>{
    if(last.current===session)return
    last.current=session
    if(!session){setGlow(false);releaseChime();return}
    if(document.hidden){releaseChime();return}
    if(chime){
      try{playChime(chime,castChimeVolume())}catch{releaseChime()}
      clearTimeout(expiry)
      expiry=window.setTimeout(releaseChime,950)
    }
    if(reduceMotion()||!smoothMotion())return
    setGlow(true)
    const timeout=window.setTimeout(()=>setGlow(false),1550*motionScale())
    return ()=>clearTimeout(timeout)
  },[session])
  useEffect(()=>releaseChime,[])
  return glow?<div className="cast-glow" aria-hidden="true" onAnimationEnd={e=>{
    if(e.target===e.currentTarget)setGlow(false)
  }}><i/><i/><i/><i/></div>:null
}

function MirrorScreen({compact=false}:{compact?:boolean}){
  const device=useHost('device')
  const platform=device?.platform==='windows'?'Windows':device?.platform==='ios'?'iOS':'Android'
  const hint=`Mirror your entire ${platform} screen`
  if(compact)return <button aria-label="Device Cast" title={hint} aria-description={hint} onClick={()=>send('screenCast')}>
    <Icon name="cast" size={17}/>Device Cast
  </button>
  return <button className="server-entry" aria-label="Device Cast" onClick={()=>send('screenCast')}>
    <Icon name="cast"/><span><strong>Device Cast</strong>
      <small title={hint}>Mirror {platform} screen</small>
    </span><Icon name="right" size={18}/>
  </button>
}

function CastPreview({item}:{item:Video}){
  const kind=item.stream?'Stream':item.audioOnly?'Audio':item.episode!=null?'Episode':'Movie'
  return <div className="cast-preview">
    <div className="cast-preview-image" aria-hidden="true"><Art key={item.id} item={item} kind="hero" eager/></div>
    <div className="cast-preview-label">
      <strong dir="auto">{item.title}</strong><small>{kind}{item.episode!=null&&" · "+code(item)}</small>
    </div>
  </div>
}

export function StreamSharing({item,start,party=false}:{item:Video;start:()=>void;party?:boolean}){
  return <div className="server share-menu">
    {party?<button className="server-entry" data-primary onClick={start}>
      <Icon name="play"/><span><strong>Play for Watch Party</strong>
        <small dir="auto">{item.title}</small></span><Icon name="right" size={18}/>
    </button>:<div className="cast-review"><CastPreview item={item}/>
      <button type="button" className="cta light cast-go" data-primary onClick={start}>
        <Icon name="play" size={17}/>Play to cast</button>
    </div>}
    <p>Start the stream on this device first. You choose when to share it.</p>
    {!party&&<MirrorScreen/>}
  </div>
}

export type LibraryPanelScreen={title?:string;cast?:'menu'|'library'|'episodes';localShare?:'library'|'review';localEpisodePick?:boolean}
export const ShareListHeader=createContext<((back:(()=>void)|null,view?:LibraryPanelScreen)=>void)|null>(null)

export function TitleChoices({items,pick,back,share=false,queryText,changeQuery,castSeries,browse}:{
  items:Video[];pick:(v:Video)=>void;back:()=>void;share?:boolean;queryText?:string;changeQuery?:(value:string)=>void
  castSeries?:(id:number)=>void;browse?:()=>void
}){
  const [typed,filter]=useState('')
  const search=queryText??typed
  const pageSize=share?40:12
  const [limit,more]=useState(pageSize)
  const library=useHost('library')
  const title=(item:Video)=>item.title+(item.episode!=null?' · '+code(item):'')
  const query=search.trim().toLowerCase()
  const grouped=localEpisodeGroups(library,share)
  const seen=new Set<number>()
  const results=items.flatMap(item=>{
    const episodes=grouped.get(item.id)
    const entry=episodes?.[0]||item
    if(seen.has(entry.id))return []
    seen.add(entry.id)
    if(query&&!(episodes||[item]).some(v=>title(v).toLowerCase().includes(query)))return []
    return [{entry,episodes}]
  })
  const shareHeader=useContext(ShareListHeader)
  const backRef=useRef(back)
  backRef.current=back
  useLayoutEffect(()=>{
    if(!shareHeader)return
    shareHeader(()=>backRef.current(),share?{localShare:'library'}:{cast:'library'})
    return ()=>shareHeader(null)
  },[shareHeader,share])
  const choose=(item:Video,episodes?:Video[])=>{
    if(episodes&&castSeries)castSeries(episodes[0].id)
    else pick(item)
  }
  return <div className={'server cast-list cast-library'+(share?' share-library':'')}>
    {!shareHeader&&<button className="choice" onClick={back}>{share?'Back to Local Share':'Back to Cast'}</button>}
      <div className={share?'share-search-row':undefined}>
      <label className="server-search"><Icon name="search" size={18}/>
        <input className="query" placeholder="Search your library" aria-label="Search your library" value={search}
          onChange={e=>{(changeQuery||filter)(e.currentTarget.value);more(pageSize)}}/></label>
        {browse&&<button className="server-secondary" onClick={browse}>
          <Icon name="episodes" size={18}/>Browse files</button>}
      </div>
      {!results.length&&<p>{items.length?'No matching titles':'No local titles'}</p>}
      <div className="cast-library-cards" role="group" aria-label="Available titles">
        {results.slice(0,limit).map(({entry:item,episodes},index)=>{
          const label=episodes?item.title:title(item)
          const hasRuntime=!episodes&&item.duration>0
          const movieRuntime=hasRuntime&&item.episode==null&&!item.audioOnly&&!item.stream
          const runtimeId=share&&hasRuntime?'share-card-meta-'+item.id:undefined
          return <button type="button" key={item.id}
            className="server-entry cast-library-card" data-cast-item={share?undefined:item.id} data-share-item={share?item.id:undefined} data-primary={index===0||undefined}
            aria-label={label} aria-describedby={runtimeId} onClick={()=>choose(item,episodes)}>
            <span className="cast-library-art" aria-hidden="true"><Art item={item} kind="hero"/></span>
            <span className="cast-library-label" data-movie-runtime={movieRuntime||undefined}>
              <strong dir="auto">{label}</strong>
              {hasRuntime&&<small id={runtimeId}>{clock(item.duration)}</small>}
            </span>
          </button>
        })}
      </div>
      {results.length>limit&&<button className="choice" onClick={()=>more(limit+pageSize)}>Show more</button>}
  </div>
}

function CastSeriesPicker({episodes,initial,choose,back}:{
  episodes:Video[];initial?:number;choose:(episode:Video)=>void;back:()=>void
}){
  const lead=episodes[0]
  const initialEpisode=episodes.find(v=>v.id===initial)
  const [season,selectSeason]=useState(initialEpisode?.season??lead.season??1)
  const [id,selectEpisode]=useState(initial)
  const seasonCounts=seasonEpisodeCounts(episodes)
  const seasons=[...seasonCounts.keys()]
  const seasonEpisodes=episodes.filter(v=>(v.season??1)===season)
  const selected=seasonEpisodes.find(v=>v.id===id)
  const header=useContext(ShareListHeader)
  const backRef=useRef(back)
  backRef.current=back
  useLayoutEffect(()=>{
    if(!header)return
    header(()=>backRef.current(),{title:lead.title,cast:'episodes'})
    return ()=>header(null)
  },[header,lead.title])
  return <section className="cast-episode-picker" aria-label="Series episodes">
    <div className="cast-series-poster">
      <Art item={lead} kind="hero"/>
      <span><strong dir="auto">{lead.title}</strong><b>{episodes.length} {episodes.length===1?'episode':'episodes'}</b></span>
    </div>
    {!header&&<button className="choice" onClick={back}>Back to Cast library</button>}
    <SeasonTabs values={seasons} season={season} counts={seasonCounts} select={next=>{if(next!==season){selectEpisode(undefined);selectSeason(next)}}}/>
    <small className="local-episode-availability" role="status">{episodeAvailability(seasonEpisodes.length,episodes.length)}</small>
    <div className="cast-episode-chips" role="group" aria-label="Choose one episode">
      {seasonEpisodes.map((v,index)=><button type="button" key={v.id}
        aria-label={'Episode '+v.episode+(v.duration>0?', '+clock(v.duration):'')}
        aria-pressed={id===v.id} data-primary={id===v.id||(!selected&&index===0)||undefined}
        onClick={()=>selectEpisode(v.id)}>
        <i aria-hidden="true">{id===v.id&&<Icon name="check" size={14}/>}</i><strong>Episode {v.episode}</strong>
        {v.duration>0&&<small>{clock(v.duration)}</small>}
      </button>)}
    </div>
    <div className="title-options cast-episode-actions">
      <button type="button" className="cta light" disabled={!selected} onClick={()=>selected&&choose(selected)}>Continue</button>
      <button type="button" onClick={back}>Cancel</button>
    </div>
  </section>
}

export function CastMenu({server,receive,close,stream}:{server:LocalServerState;receive:()=>void;close:()=>void;stream:(item:Video)=>void}){
  const library=useHost('library')
  const navHeader=useContext(ShareListHeader)
  const {items}=library
  const [choosing,choose]=useState(false)
  const [picked,pick]=useState<number>()
  const [seriesId,openSeries]=useState<number>()
  const [seriesEpisode,previousEpisode]=useState<number>()
  const [filterText,filterTitles]=useState('')
  const previous=useRef<number|undefined>(undefined)
  const root=useRef<HTMLDivElement>(null)
  const eligible=items.filter(item=>item.id>0&&item.id!==2147483647)
  const selected=eligible.find(item=>item.id===picked)
  const series=seriesId==null?undefined:localEpisodeGroups(library).get(seriesId)
  function backToLibrary(){if(seriesId!=null)previous.current=seriesId;openSeries(undefined);previousEpisode(undefined)}
  const active=!!castMedia(server)&&server.role==='host'
  const homeMenu=server.role!=='guest'&&!active&&!selected&&!series&&!choosing
  useLayoutEffect(()=>{
    if(!homeMenu||!navHeader)return
    navHeader(null,{cast:'menu'})
    return ()=>navHeader(null)
  },[homeMenu,navHeader])
  const wasCasting=useRef(active)
  useEffect(()=>{
    if(wasCasting.current&&!active&&server.role==='off')close()
    wasCasting.current=active
  },[active,server.role,close])
  useEffect(()=>{
    if(!root.current)return
    const returning=choosing&&!selected&&!series&&previous.current!=null
    const scroller=root.current.closest('.panel-content')
    if(scroller)scroller.scrollTop=0
    const oldTitle=returning?root.current.querySelector<HTMLElement>('[data-cast-item="'+previous.current+'"]'):null
    if(returning)previous.current=undefined
    if(document.body.dataset.remote==='true'||returning){
      (oldTitle||root.current.querySelector<HTMLElement>('[data-primary]:not(:disabled),.cast-list button'))?.focus()
    }
  },[choosing,picked,active,seriesId])
  if(server.role==='guest')return <div className="server share-menu cast-menu">
    <h3>Built-in Cast</h3>
    <p>This connection has no cast title. Disconnect to receive a new cast.</p>
    <button className="choice" data-primary onClick={()=>send('serverLeave')}>Disconnect</button>
    <div className="mirror-screen"><MirrorScreen/></div>
  </div>
  return <div ref={root}>
    {selected?.stream&&!active?<StreamSharing item={selected} start={()=>stream(selected)}/>:
    active||selected?<CastControls key={selected?.id??0} server={server} item={selected} fromDetails close={close}
      episodePreview={!!series&&selected?.episode!=null}
      backToTitles={selected?()=>{if(!series)previous.current=selected.id;pick(undefined)}:undefined}/>:
    series?<CastSeriesPicker key={seriesId} episodes={series} initial={seriesEpisode} back={backToLibrary}
      choose={episode=>{previousEpisode(episode.id);pick(episode.id)}}/>:choosing?
      <TitleChoices items={eligible} back={()=>choose(false)} pick={item=>pick(item.id)} queryText={filterText} changeQuery={filterTitles} castSeries={openSeries}/>
      :<div className="server share-menu cast-menu cast-home-menu">
        <h3>Built-in Cast</h3>
        <button className="server-entry" aria-label="Cast a title" disabled={!eligible.length} onClick={()=>choose(true)}>
          <Icon name="play"/><span><strong>Cast a title</strong>
          <small>{eligible.length?'Send on the same Wi‑Fi':'Add a local file first'}</small></span><Icon name="right" size={18}/>
        </button>
        <button className="server-entry" aria-label="Receive Cast" data-primary onClick={receive}>
          <Icon name="network"/><span><strong>Receive Cast</strong>
          <small>Watch or listen here</small></span><Icon name="right" size={18}/>
        </button>
        <MirrorScreen/>
      </div>}
  </div>
}

export const CastModeHeader=createContext<(back:(()=>void)|null,movieDetails?:boolean)=>void>(()=>{})

function CastCamera({size=18}:{size?:number}){
  return <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" focusable="false"
    fill="none" stroke="currentColor" strokeWidth="1.85" strokeLinecap="round" strokeLinejoin="round">
    <rect x="2.5" y="5.5" width="13.5" height="13" rx="2.5"/>
    <path d="m16 10 5.5-3v10L16 14"/>
  </svg>
}

export function CastControls({server,item,fromDetails=false,compactTitle=fromDetails,movieDetails=false,close,party,backToTitles,episodePreview=false,onRequest,closeAfterStop=close}:{
  server:LocalServerState;item?:Video;fromDetails?:boolean;compactTitle?:boolean;movieDetails?:boolean;close:()=>void;party?:()=>void;backToTitles?:()=>void;episodePreview?:boolean
  onRequest?:()=>void;closeAfterStop?:()=>void
}){
  const video=useHost('video')
  const library=useHost('library')
  const windows=useHost('device')?.platform==='windows'
  const sent=useRef(false)
  const [wave,show]=useState(false)
  const [mode,setMode]=useState(false)
  const [listen,selectAudio]=useState(false)
  const updateHeader=useContext(CastModeHeader)
  const updateListHeader=useContext(ShareListHeader)
  const listBack=useRef(backToTitles)
  listBack.current=backToTitles
  const primary=useRef<HTMLButtonElement>(null)
  const restoreFocus=useRef(false)
  const choosingMode=mode&&compactTitle&&!server.connecting&&server.role==='off'
  const canReturn=!!backToTitles&&!mode&&!server.connecting&&server.role==='off'
  useLayoutEffect(()=>{
    if(!updateListHeader||!canReturn)return
    updateListHeader(()=>listBack.current?.())
    return ()=>updateListHeader(null)
  },[canReturn,updateListHeader])
  useLayoutEffect(()=>{
    if(!choosingMode)return
    updateHeader(()=>{
      restoreFocus.current=true
      setMode(false)
      selectAudio(false)
    },movieDetails)
    return ()=>updateHeader(null)
  },[choosingMode,movieDetails,updateHeader])
  useLayoutEffect(()=>{
    if(!restoreFocus.current)return
    restoreFocus.current=false
    primary.current?.focus({preventScroll:true})
  },[mode])
  const canExtract=windows&&!item?.stream
  const audioCast=listen&&canExtract&&!item?.audioOnly
  const movieMode=choosingMode&&movieDetails
  const moviePosition=video&&video.id===item?.id&&!video.sample?video.time:item?.position
  const media=castMedia(server)
  const source=library.items.find(v=>v.id===server.castSourceId&&!v.stream)
  const here=video?.id===server.castSourceId&&!video?.sample
  useEffect(()=>{
    if(!sent.current||server.connecting)return
    if(!media||server.role!=='host'){
      if(server.message)sent.current=false
      return
    }
    sent.current=false
    show(!reduceMotion()&&smoothMotion())
    const timer=window.setTimeout(()=>show(false),1500)
    return ()=>clearTimeout(timer)
  },[server.connecting,server.role,server.message,media?.id])
  function begin(audio=audioCast){
    if(!item||server.connecting||sent.current||server.role!=='off'||item.id<=0||item.id===2147483647)return
    if(item.stream&&(fromDetails||!video?.torrent||video.localServer||!['playing','paused'].includes(video.state)))return
    if(fromDetails?video&&!video.sample:video?.id!==item.id||video.sample)return
    sent.current=true
    if(video?.volume!==0)prepareChime()
    onRequest?.()
    send(fromDetails?'serverCastTitle':'serverCast',{id:item.id,...(audio?{audioOnly:true}:{})})
  }
  function watch(device=0){
    if(!server.room||(!source&&!here))return
    if(device||server.following)send('serverSync',{room:server.room,device})
    if(!here&&source)play(source)
    else if(!device&&video?.state==='paused')send('mediaPlaying',{id:video.id,value:true})
    close()
  }
  function stop(){
    sent.current=false;releaseChime()
    send('serverLeave');closeAfterStop()
  }
  return <section className="cast-controls">
    {server.message&&<p role="alert">{server.message}</p>}
    {media&&server.role==='host'?<>
      <div className="cast-now"><span className={wave?'cast-flow':undefined} onAnimationEnd={()=>show(false)}>
        <Icon name="cast" size={24}/></span><div><strong>{media.title}</strong>
        <small role="status">{server.following?(server.senderMuted?'Audio on Device ':'Following Device ')+server.following:server.members?server.members+' connected':'Waiting for a screen'} · {server.room}</small></div></div>
      {server.code&&<div className="cast-pair">
        <div className="cast-code" aria-label="One-time code">{server.code.slice(0,4)} {server.code.slice(4)}</div>
        <p>Cast → Receive Cast · Same Wi-Fi</p>
      </div>}
      <div className="cast-live-actions">
        {(here||source)&&<button data-primary className="cta light" onClick={()=>watch()}>
          {server.following?'Watch independently':here?'Keep watching':'Watch here'}</button>}
        <button className="choice" onClick={stop}>Stop casting</button>
        {(here||source)&&(server.syncDevices||[]).map(id=><button className="choice" key={'sync'+id} aria-pressed={id===server.following}
          onClick={()=>watch(id)}>{id===server.following?'Synced with':'Sync with'} Device {id}</button>)}
        {(server.devices||[]).map(id=><button key={'remove'+id} className="choice" onClick={()=>send('serverKick',{id})}>Disconnect device {id}</button>)}
        {!server.code&&<button className="choice" onClick={()=>{if(!server.members)prepareChime();send('serverRenew')}}>Connect another screen</button>}
      </div>
    </>:server.connecting?<><LoadingStatus>Starting Cast…</LoadingStatus><button className="choice" onClick={stop}>Cancel</button></>:item&&
    (compactTitle?<div className="title-pop title-cast" data-stage={choosingMode?'mode':'method'}>
      <div className="title-picture" data-preview={item.audioOnly||choosingMode&&audioCast?'audio':choosingMode?'video':undefined}>
        <Art item={item} kind="hero" eager/>
        {(item.audioOnly||choosingMode&&audioCast)?<span className="cast-art-note"><Icon name="note" size={44}/></span>:
          choosingMode&&<span className="cast-art-camera"><CastCamera size={19}/></span>}
        {episodePreview&&!choosingMode&&item.duration>0&&<div className="cast-episode-timeline">
          <span aria-hidden="true"><i style={{width:(item.finished?100:progress(item))+'%'}}/></span>
          <b aria-label={'Runtime '+clock(item.duration)}>{clock(item.duration)}</b>
        </div>}
      </div>
      {movieDetails?<div className="movie-cast-meta">
        <div><strong dir="auto" title={item.title}>{item.title}</strong>
          <span className="movie-cast-kind" aria-hidden="true">{movieMode&&audioCast&&<Icon name="note" size={25}/>}</span>
        </div>
        {moviePosition!=null&&Number.isFinite(moviePosition)&&moviePosition>=0?
          <small aria-label={'Playback position '+clock(moviePosition)}>{clock(moviePosition)}</small>:<small>Movie</small>}
      </div>:<><strong dir="auto">{item.title}</strong>
        <small>{item.audioOnly?'Audio':item.episode!=null?(episodePreview?'Season '+(item.season??1)+' · Episode '+item.episode:code(item)):'Movie'}</small></>}
      {choosingMode?<div className="title-options" role="group" aria-label="Cast mode" data-movie-audio-preview={movieMode?audioCast:undefined}>
        <button ref={primary} type="button" data-primary onFocus={()=>selectAudio(false)} onPointerEnter={()=>selectAudio(false)} onClick={()=>begin(false)}>
          <CastCamera/><span>Video &amp; Audio</span></button>
        <button type="button" disabled={!canExtract} title={canExtract?'Send just the audio':item.stream?'Audio-only Cast is unavailable for streams':'Casting only the soundtrack requires Windows'}
          onFocus={()=>selectAudio(true)} onPointerEnter={()=>canExtract&&selectAudio(true)} onClick={()=>begin(true)}>
          <Icon name="note" size={18}/><span>Audio only</span></button>
      </div>:<div className="title-options" role="group" aria-label="Cast method">
        <button ref={primary} type="button" data-primary onClick={()=>{
          if(item.audioOnly){begin(false);return}
          restoreFocus.current=true
          setMode(true)
        }}><Icon name="cast" size={18}/><span>Start casting</span></button>
        <MirrorScreen compact/>
      </div>}
      {party&&!choosingMode&&<button type="button" className="cast-party" onClick={party}><Icon name="network" size={17}/>Watch Party</button>}
    </div>:
    <div className="cast-setup" data-party={party?'true':undefined}>
      <div className="cast-review">
        <CastPreview item={item}/>
        <button type="button" className="cta light cast-go" data-primary onClick={()=>begin()}>
          <Icon name={item.audioOnly||audioCast?"audio":"cast"} size={19}/>
          {item.audioOnly||audioCast?'Share audio':'Start casting'}
        </button>
        <button type="button" className="cast-cancel" aria-label="Cancel Cast" onClick={close}>
          <Icon name="close" size={20}/>
        </button>
      </div>
      <div className="cast-send" role="group" aria-label="Built-in Cast">
        {!item.audioOnly&&<div className="group-options" role="group" aria-label="Start playback on receiver">
          <div>{[false,true].map(value=><button key={String(value)} aria-pressed={audioCast===value} disabled={value&&!canExtract}
            onClick={()=>selectAudio(value)}>{value?'Audio only':'Video & audio'}</button>)}</div>
        </div>}
        <p>{fromDetails?'Pair on the same Wi-Fi.':'Pauses here.'}{' '}
          {item.audioOnly?'Shares the audio file.':audioCast?'Streams audio only, without the picture.':canExtract?'Shares the full video.':item.stream?'Audio-only Cast is unavailable for streams.':'To stream only the audio from a movie, cast from Windows.'}</p>
      </div>
      <div className="cast-actions">
        <div className="cast-ways">
          {party&&<button aria-label="Watch Party" title="Watch this stream in sync" onClick={party}>
            <Icon name="network" size={17}/>Watch Party
          </button>}
          <MirrorScreen compact/>
        </div>
      </div>
    </div>)}
  </section>
}
