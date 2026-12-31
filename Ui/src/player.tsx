import {LoadingRing,LoadingStatus} from './loading'
import {useEffect, useMemo, useLayoutEffect, useRef, useState, type ReactNode, type CSSProperties} from 'react'
import {clock,code,play,preference,reviewStream,send,useFacts,useHost,type Details,type Video,type Track,type Playback} from './native'
import {AudioQuality,Listening} from './listening'
import {MenuPages} from './menu-pages'
import {reduceMotion,usePopupAnchor,usePullToClose} from './motion'
import {Icon,Tool,Skip} from './icons'
import {TrackPopup} from './title'
import {arrows,autoFocusElement,useKey} from './navigation'

import {cachedCover} from './posters'
import {Playlists} from './playlists'
import {SharedFiles} from './server'
import {GroupChat,HostGroup} from './group-chat'
import {CastControls,castMedia,CastModeHeader,ShareListHeader,type LibraryPanelScreen} from './cast'
import {Brightness} from './brightness'
import {PlaybackTools} from './playback-tools'
import {RatePicker,SleepTimer,Sync,syncOffset} from './playback-options'
import {nextMovie} from './genres'
import {Ending,inCredits} from './ending'
import {EpisodePicker,dismissEpisodes} from './episode-picker'
import {chapterSkip,JumpToTime} from './transport'
import {readShortcuts} from './shortcuts'

const sizes=['Fit','Fill','Stretch'] as const
type Panel='Brightness boost'|'Cast'|'Picture size'|'Shared files'|'Video track'|'Playback tools'|'Sleep timer'|'Playlists'|'Go to time'|'Chapters'|'Watch Party'|'Moments'|'Audio & Subtitles'|'Audio'|'Subtitles'|'Playback speed'|'Playback info'|'Controls'|'Episodes'|'Audio quality'
export function PanelView({title,children,close,movieCastOrigin=false,movieShareChild=false,focusOnOpen=false}:{
  title:string;children:ReactNode;close:()=>void;movieCastOrigin?:boolean;movieShareChild?:boolean;focusOnOpen?:boolean
}) {
  const panel=useRef<HTMLElement>(null)
  const [mode,setMode]=useState<{back:()=>void;movieDetails:boolean}|null>(null)
  const modeBack=mode?.back
  const updateHeader=useMemo(()=> (back:(()=>void)|null,movieDetails=false)=>setMode(back?{back,movieDetails}:null),[])
  const [shareBack,setShareBack]=useState<null|(()=>void)>(null)
  const [shareScreen,setShareScreen]=useState<LibraryPanelScreen>()
  const updateShareHeader=useMemo(()=> (back:(()=>void)|null,view?:LibraryPanelScreen)=>{
    setShareBack(()=>back)
    setShareScreen(view)
  },[])
  usePopupAnchor(panel,title)
  usePullToClose(panel,close,'.panel-header')
  useEffect(()=>{
    const origin=document.activeElement
    const target=panel.current?.querySelector<HTMLElement>('[data-primary]:not(:disabled),[aria-pressed=true]')||panel.current?.querySelector<HTMLElement>('.panel-header .tool')
    if(document.body.dataset.remote==='true')target?.focus()
    else if(focusOnOpen)target?.focus({preventScroll:true})
    return ()=>{if(origin instanceof HTMLElement)origin.focus({preventScroll:true})}
  },[title,focusOnOpen])
  const bottom=title==='Brightness boost'||title==='Cast'||title==='Moments'||title==='Playback speed'||title==='Audio'||title==='Subtitles'||title==='Audio quality'
  return <div className={bottom?'dimmer bottom-picker':'dimmer'} onClick={close}><section ref={panel} className="panel" role="dialog" aria-modal="true" aria-label={shareScreen?.title||title} data-cast-screen={shareScreen?.cast} data-movie-cast-mode={mode?.movieDetails||undefined} data-movie-cast-method={movieCastOrigin&&!modeBack||undefined} data-movie-share-child={movieShareChild||undefined} data-local-share-screen={shareScreen?.localShare} data-local-episode-pick={shareScreen?.localEpisodePick||undefined} data-cast-nested={title==='Cast'&&!!(modeBack||shareBack)||undefined} onClick={e=>e.stopPropagation()}>
    <div className="panel-header" data-mode={!!(modeBack||shareBack)}>{modeBack&&<Tool name="back" label="Back to cast methods" style="cast-panel-back" click={modeBack}/>} {shareBack&&<Tool name="back" label="Back" style={title==='Cast'?'cast-panel-back':shareScreen?.localShare?'local-share-panel-back':undefined} click={shareBack}/>}<h2>{modeBack?'Cast mode':shareScreen?.title||(title==='Brightness boost'?'Brightness':title)}</h2><MenuPages/><Tool name="close" label={'Close '+title} click={close}/></div>
    <div className="panel-content"><CastModeHeader.Provider value={updateHeader}><ShareListHeader.Provider value={updateShareHeader}>{children}</ShareListHeader.Provider></CastModeHeader.Provider></div>
  </section></div>
}
export function Choice({name,on,action,disabled=false,pending=false,destructive=false}:{name:string;on?:boolean;action:()=>void;disabled?:boolean;pending?:boolean;destructive?:boolean}){
  return <button className="choice" disabled={disabled} onClick={action} aria-pressed={on}
    aria-busy={pending||undefined} data-destructive={destructive||undefined}>
    <span>{name}</span>{pending?<LoadingRing/>:on&&<Icon name="check" size={19}/>}
  </button>
}

function PlaybackSummary({status}:{status:Playback}){
  const [details,expand]=useState(false)
  const device=useHost('device')
  const summary=useRef<HTMLElement>(null)
  // Keep the first line in view when expanding on a landscape phone or TV.
  const resetPosition=useRef(false)
  useLayoutEffect(()=>{
    if(!resetPosition.current)return
    resetPosition.current=false
    const box=summary.current?.closest('.panel-content')
    if(box)box.scrollTop=0
    if(device?.tv||document.body.dataset.remote==='true'){
      const target=summary.current?.querySelector<HTMLElement>(details?'.stat':'.details-toggle')
      target?.focus({preventScroll:true})
    }
  },[details,device?.tv])
  const rows=(status.info||[]).filter(([,value])=>!!value)
  const essentials=['Video','Audio source','Dropped frames']
  const compact=essentials.flatMap(label=>{
    const row=rows.find(([name])=>name===label)
    if(!row)return []
    let value=row[1]
    if(label==='Dropped frames'&&status.lost!=null)value=String(status.lost)
    if(label==='Video'&&status.width>0&&status.height>0){
      const fps=status.fps?Number(status.fps.toFixed(2))+' fps':''
      value=status.width+' × '+status.height+(fps?' · '+fps:'')
    }
    return [[label==='Audio source'?'Audio':label,value]]
  })
  if(!rows.length)return null
  return <section className="playback-summary" ref={summary}>
    <div id="playback-readings">
      {(details||!compact.length?rows:compact).map(([key,val])=>
        <p className="stat" key={key} tabIndex={details?0:undefined}><span>{key}</span><strong>{val}</strong></p>)}
    </div>
    {compact.length>0&&rows.length>compact.length&&
      <button className="details-toggle" aria-controls="playback-readings" aria-expanded={details} onClick={()=>{resetPosition.current=true;expand(!details)}}>
        {details?'Fewer details':'More details'}<Icon name="down" size={17}/>
      </button>}
  </section>
}
function PauseTitle({item,detail}:{item:Video;detail:Details|null}){
  const [online,setOnline]=useState(navigator.onLine)
  useEffect(()=>{
    const offline=()=>setOnline(false)
    window.addEventListener('offline',offline)
    return ()=>window.removeEventListener('offline',offline)
  },[])
  // Reuse a matching description already on the title page. Pausing never
  // fetches data, artwork or a second video frame.
  const info=online&&preference('online')==='On'?detail:null
  const episode=info?.episodes?.find(ep=>ep.season===item.season&&ep.number===item.episode)
  const description=item.episode!=null?episode?.summary:info?.description
  return <div className="pause-title">
    <div className="pause-copy">
      <span>{item.audioOnly?"You're listening to":"You're watching"}</span>
      <h1 dir="auto">{item.title}</h1>
      {item.episode!=null&&<p className="pause-episode">
        {item.season!=null&&<>Season {item.season} <i>·</i> </>}Episode {item.episode}
        {episode?.title&&<b dir="auto">{episode.title}</b>}
      </p>}
      {description&&<p className="pause-story" dir="auto">{description}</p>}
    </div>
    <span className="pause-status" role="status">Paused</span>
  </div>
}
function SessionInfo(){
  const party=useHost('party')
  const pin=party?.code
  const count=party?.members||0
  return <div className="session-info">
    <h3>{party?.role==='host'?'Hosting '+party.title:'Watching '+party?.title}</h3>
    {party?.chat&&<GroupChat party={party}/>}
    {party?.role==='host'?<>
      <div className="room-badge"><Icon name="network" size={20}/>Open Player · {party.room}</div>
      {pin?<div className="host-pin">
        <output aria-label="Pairing code">{pin.slice(0,4)} {pin.slice(4)}</output>
        <p>One use · Valid for 5 minutes</p>
      </div>:<p>{count?'Use a new code to add another guest.':'This code is no longer active.'}</p>}
      <p>On the other device, open Watch Party on the same Wi-Fi and choose this room.</p>
      <div className="session-members"><Icon name="lock" size={17}/>{count} {count===1?'guest':'guests'} connected · Encrypted</div>
      {!!party.devices?.length&&<section className="session-devices">
        <h4>Connected devices</h4>
        <p>Allow play, pause and seeking for everyone in the room.</p>
        {party.devices.map(peer=><Choice key={peer.id}
          name={(peer.allowed?'Stop sharing controls':'Share controls')+' · Device '+peer.id}
          on={peer.allowed} action={()=>send('shareControl',{room:party.room,device:peer.id,allowed:!peer.allowed})}/>)}
      </section>}
      <Choice name="New pairing code" disabled={count>=6} action={()=>send('newCode')}/>
    </>:<>
      <div className="session-members"><Icon name="lock" size={17}/>Encrypted connection</div>
      {!!party?.deviceId&&<h4>This device · Device {party.deviceId}</h4>}
      <p>{party?.canControl?'You can play, pause and seek for everyone.':'The host controls playback and seeking.'} Audio, subtitles, volume and picture size stay on this device.</p>
    </>}
  </div>
}
function OpeningFrame({item,message}:{item:Video;message?:string}){
  const picture=useRef<HTMLImageElement>(null)
  useLayoutEffect(()=>{
    if(message)return
    const img=picture.current
    const cached=cachedCover(item.id,innerHeight>innerWidth)
    if(!img||!cached)return
    const url=URL.createObjectURL(cached)
    img.src=url
    return ()=>URL.revokeObjectURL(url)
  },[item.id,message])
  return <div className={'opening-frame'+(message?' stream-opening':'')} role="status" aria-label={message?undefined:'Opening video'}>
    {!message&&<img alt="" ref={picture}/>}
    {message?<><div className="stream-heading" dir="auto">{item.episode!=null&&<small>{code(item)}</small>}{item.title}</div>
      <div className="stream-stage"><LoadingRing className="playback-loader"/><span>{message}</span></div></>:<div className="opening-loader"><LoadingRing className="playback-loader"/></div>}
  </div>
}

export function Player({item,initialMenu}:{item:Video;initialMenu?:'Cast'|'Watch Party'}) {
  const pendingMenu=useRef(initialMenu)
  const device=useHost('device')!
  const library=useHost('library')
  const status=useHost('video')!
  const session=useHost('party')
  const server=useHost('server')
  // Saved streams have their own catalog IDs and episode/track state.
  // The isolated room and legacy guest paths still use a shared guest ID.
  const streaming=!!status.localServer||!!status.torrent&&!item.stream
  const guest=!streaming&&session?.role==='guest'
  const hasControls=guest&&session?.canControl===true&&!!session.deviceId
  const sharing=guest||session?.role==='host'
  const shared=status.localServer&&server?.role==='guest'?server.items:undefined
  const sharedIndex=shared?.findIndex(entry=>entry.id===status.mediaId)??-1
  const receivedAudio=!!status.sharedTitle&&(guest||sharedIndex>=0)
  const canPip=device.pip&&!status.sample&&status.id===item.id&&
    (status.state==='playing'||status.state==='paused')&&(!item.audioOnly||receivedAudio)
  // Every server title uses the reserved guest item ID. A late input from
  // the previous title must never seek or change tracks on the next one.
  function control(action:string,data:Record<string,unknown>={}){
    if(guest&&['pause','seek','seekBy','mediaPlaying'].includes(action)){
      if(hasControls){
        const operation=action==='mediaPlaying'?'pause':action
        const value=action==='pause'?Number(status.state==='playing'):action==='mediaPlaying'?Number(!data.value):Math.round(Number(data.value))
        send('partyControl',{device:session.deviceId,operation,value})
      }
      return
    }
    send(action,status.localServer?{...data,mediaId:status.mediaId}:data)
  }
  function sharedFile(delta:number){
    if(sharedIndex<0||!shared)return
    const entry=shared[sharedIndex+delta]
    if(!entry)return
    send('serverPlay',{id:entry.id,previous:status.mediaId,...(delta===0?{restart:true}:{})})
    open(null)
  }
  const remote=guest||streaming
  const casting=!!server&&server.role==='host'&&!!castMedia(server)
  const liveStream=!!item.stream&&!!status.torrent&&!status.sample&&!remote&&item.id===status.id
  const canCast=!!server&&!status.sample&&!sharing&&!session?.connecting&&(!item.stream||liveStream)&&!remote&&
    (casting||(server.role==='off'&&!server.folders?.length&&!server.scanning&&!server.connecting&&
        (status.state==='playing'||status.state==='paused')))
  const canShare=device.moments&&!item.stream&&!guest&&!streaming&&(!server||server.role==='off'&&!server.connecting)
  const titleDetail=useFacts(remote?undefined:item.id)
  const [openedDetail]=useState(()=>remote?null:titleDetail)
  const [flash,pulse]=useState<'play'|'pause'|null>(null)
  const previousState=useRef(status.state)
  const opened=useRef(false)
  useLayoutEffect(()=>{if(status.state!=='loading')opened.current=true},[status.state])
  const [visible,show]=useState(true)
  // Opening a menu never grants a room guest control of another screen.
  // Only resume a pause requested by this instance for the current item.
  const [engaged,engage]=useState(false)
  const [autoPause,setAutoPause]=useState<'held'|'returning'|null>(null)
  const quietSeek=useRef(false)
  const [locked,lock]=useState(false)
  const [panel,open]=useState<Panel|null>(session?.role==='host'?'Watch Party':null)
  const infoKeyboard=useRef(false)
  const openingShare=useRef<'Cast'|'Watch Party'|null>(null)
  useEffect(()=>{
    if(openingShare.current==='Cast'&&(server?.role!=='off'||!server.connecting&&server.message))openingShare.current=null
  },[server?.role,server?.connecting,server?.message])
  useEffect(()=>{
    if(openingShare.current==='Watch Party'&&(session?.role!=='off'||!session.connecting&&session.message))openingShare.current=null
  },[session?.role,session?.connecting,session?.message])
  const [scrub,preview]=useState<number|null>(null)
  const [drag,dragging]=useState(false)
  const windows=device.platform==='windows'
  const mobile=device.platform==='android'&&!device.tv
  const audioLimit=device.audioDelayLimit??(device.platform==='android'?2000:60000)
  const grip=useRef<{id:number;x:number;y:number;start:number;width:number;thumb:boolean;moved:boolean}|null>(null)
  const [frame,thumbnail]=useState<number|null>(null)
  const [level,setLevel]=useState<number|null>(null)
  const [volumeOpen,setVolumeOpen]=useState(false)
  const [light,setPictureLight]=useState(100)
  const nextLight=useRef(100),pendingLight=useRef(0)
  const advanced=preference('advancedBrightness')==='On'&&!item.audioOnly&&!status.sample
  const volumeLimit=preference('boostSound')==='On'&&status.volumeLimit===200?200:100
  useEffect(()=>{
    nextLight.current=100;setPictureLight(100)
    return ()=>{cancelAnimationFrame(pendingLight.current);pendingLight.current=0}
  },[status.id,status.mediaId])
  function pictureLight(update:number){
    setPictureLight(update);nextLight.current=update
    if(!pendingLight.current)pendingLight.current=requestAnimationFrame(()=>{
      pendingLight.current=0
      control('pictureLight',{id:status.id,value:nextLight.current})
    })
  }
  const volumeControl=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    if(!volumeOpen)return
    if(!visible||locked||panel||status.sample){
      setVolumeOpen(false);return
    }
    const dismiss=()=>{setVolumeOpen(false);setLevel(null)}
    const outside=(e:PointerEvent)=>{
      if(e.target instanceof Node&&!volumeControl.current?.contains(e.target)){
        // Dismissing a slider by tapping the picture isn't a playback command.
        if(e.target instanceof Element&&e.target.closest('.surface'))e.stopPropagation()
        dismiss()
      }
    }
    window.addEventListener('pointerdown',outside,true)
    window.addEventListener('blur',dismiss)
    return ()=>{
      window.removeEventListener('pointerdown',outside,true)
      window.removeEventListener('blur',dismiss)
    }
  },[volumeOpen,visible,locked,panel,status.sample])
  const [tip,label]=useState<string|{seek:string}>('')
  const [seekNotice,setSeekNotice]=useState<{side:'left'|'right';text:string}|null>(null)
  const seekNoticeTimer=useRef(0)
  const [lightLevel,setLight]=useState(status.brightness??55)
  const brightness=useRef(lightLevel)
  // A loading event may precede Android's first window brightness reading.
  const lightReady=useRef(status.brightness!=null)
  useEffect(()=>{
    if(!lightReady.current&&status.brightness!=null){
      lightReady.current=true
      setLight(status.brightness)
      brightness.current=status.brightness
    }
  },[status.brightness])
  const [moment,setMoment]=useState(0)
  const [rangeStart,mark]=useState<number>()
  const [requested,requestShare]=useState(false)
  function showMoments(){
    if(!seekable||!canShare)return
    // Hold this timestamp while the user reads the dialog. The film can continue.
    setMoment(Math.max(0,Math.min(status.duration-1,Math.round(status.time))))
    requestShare(false)
    open('Moments')
  }
  function shareMoment(){
    if(!seekable||!canShare||session?.connecting)return
    if(session?.role==='host')open('Watch Party')
    else requestShare(true)
    send('shareMoment',{id:item.id,position:moment})
  }
  function dismissPanel(alreadyCancelled=false){
    if(autoPause==='held'&&engaged){engage(false);show(false)}
    if(panel==='Episodes'){
      dismissEpisodes(()=>open(now=>now==='Episodes'?null:now))
      return
    }
    if(panel==='Moments'&&requested&&session?.connecting)send('leave')
    if(panel==='Cast'||panel==='Watch Party'){
      // A click can dismiss the sheet before the native host reports startup.
      // Closing a live session's controls is not the same as ending the session.
      const requested=openingShare.current===panel
      openingShare.current=null
      if(!alreadyCancelled&&panel==='Cast'&&server?.role==='off'&&(requested||server.connecting))send('serverClear')
      if(!alreadyCancelled&&panel==='Watch Party'&&session?.role==='off'&&(requested||session.connecting))send('leave')
    }
    open(null)
  }
  function closePanel(){dismissPanel()}
  useEffect(()=>{
    if(panel==='Moments'&&requested&&session?.role==='host')open('Watch Party')
  },[panel,requested,session?.role])
  const lastTap=useRef({at:0,x:0})
  const tapTimer=useRef(0)
  const gesture=useRef({x:0,y:0,start:0,volume:0,brightness:0,mode:'',target:0})
  const timeoutLabel=preference('hide')
  const hideAfter=timeoutLabel==='Never'?0:(Number.parseInt(timeoutLabel,10)||3)*1000
  const bar=useRef<HTMLInputElement>(null)
  const holder=useRef(0),hide=useRef(0),boost=useRef(false),keyboard=useRef(false)
  const enabled=useRef(true)
  const series=item.episode!=null
  const skip=Number.parseInt(preference('skip'))||10
  const row=library.rows.find(r=>r.entries.some(i=>library.items[i].id===item.id))
  const episodes=row?.entries.map(i=>library.items[i])||[]
  const current=series?episodes.findIndex(v=>v.id===item.id):-1
  const lists=useHost('playlists')
  const list=lists?.find(l=>l.id===status.listId)
  const at=list?.ids.indexOf(item.id)??-1
  const nextId=list&&at>=0?(list.ids[at+1]??(list.looping?list.ids[0]:undefined)):undefined
  const genres=useHost('genreIndex')
  useHost('settings')
  const autoFilm=preference('nextMovie')==='On'&&!series&&!item.audioOnly&&!item.stream&&status.listId==null&&
    !streaming&&!sharing&&!status.sample&&preference('repeat')!=='Current video'&&preference('repeat')!=='Series'
  const movie=useMemo(()=>autoFilm?nextMovie(item,library,genres):undefined,[autoFilm,item,library,genres])
  // Only a real following episode gets a Next button. Explicit playlists
  // keep their media keys and related films can still be queued for EOF.
  const following=current>=0?episodes[current+1]:undefined
  const next=!sharing&&!streaming&&!status.sample&&!item.audioOnly&&series&&following?.episode!=null&&
    (!list||nextId===following.id)?following:undefined
  const inQueue=!!list&&nextId!=null&&!sharing&&!streaming&&!status.sample
  const previousId=list&&at>=0?(list.ids[at-1]??(list.looping?list.ids[list.ids.length-1]:undefined)):undefined
  const closeLabel=item.audioOnly?'Close audio':'Close video'
  const advance=()=>{
    if((next||inQueue)&&!sharing)send('nextEpisode',{id:item.id})
  }
  const openingStream=!!status.torrent&&status.state==='loading'&&!opened.current
  const seekable=!openingStream&&status.seekable&&!status.sample&&(!guest||hasControls)&&status.duration>0
  const canHostStream=liveStream&&seekable&&!!session&&!sharing&&!session.connecting&&
    (!server||server.role==='off'&&!server.connecting&&!server.scanning&&!server.folders?.length)&&
    (status.state==='playing'||status.state==='paused')
  useEffect(()=>{
    const menu=pendingMenu.current
    if(!menu||status.state==='loading')return
    pendingMenu.current=undefined
    if(liveStream&&(menu==='Cast'?canCast:canHostStream))open(menu)
  },[liveStream,canCast,canHostStream,status.state])
  const videoTracks=status.video
  const multipleVideos=!item.audioOnly&&!status.sample&&!!videoTracks&&videoTracks.length>1
  const skipCue=series&&seekable&&!drag&&scrub==null?chapterSkip(status.chapters,status.time,status.duration):undefined
  const volume=level??status.volume
  const total=Math.max(1,status.duration)
  const time=scrub??status.time
  const progress=Math.min(100,Math.max(0,time*100/total))
  const playing=status.state==='playing'
  const paused=status.state==='paused'
  const finished=status.state==='ended'&&!remote
  const [watchFull,watch]=useState(false)
  const [chooseMore,more]=useState(false)
  useEffect(()=>{if(finished){watch(false);more(false);opened.current=false}},[finished])
  const expand=()=>{watch(true);more(false);send('watchCredits',{id:item.id});reveal()}
  const single=preference('repeat')!=='Current video'&&(!!list||preference('repeat')!=='Series')
  const credits=inCredits(status.chapters,status.time,status.duration)
  // Pauses, speed changes, buffering and seeks cannot outrun the episode.
  const remaining=Math.max(0,status.duration-status.time)
  const windowMs=Math.min(10000,Math.floor(status.duration/5))
  const canOffer=!status.buffering&&!status.repeatRange&&!sharing&&!streaming&&!watchFull&&playing&&!locked&&!panel&&!drag&&scrub==null&&!status.boost&&single
  const tail=windowMs>0&&remaining<=windowMs
  const hasSuggestions=!item.audioOnly&&!next&&!movie&&!inQueue&&canOffer&&(tail||credits)&&library.rows.some(r=>
    r!==row&&library.items[r.current]&&!library.items[r.current].audioOnly&&library.items[r.current].id!==item.id)
  const ending=!next&&!inQueue&&(finished||hasSuggestions&&(credits||chooseMore&&tail))
  const nearEnd=!!next&&playing&&tail
  const finalPrompt=hasSuggestions&&!ending&&tail
  const secondsLeft=Math.max(1,Math.ceil(remaining/1000))
  const countdown=nearEnd&&canOffer&&preference('autonext')==='On'
  const canStay=!!(movie||inQueue&&preference('autonext')==='On')&&!next&&canOffer&&tail
  // Arm an ID, never a wall clock timer. Only the native EOF advances.
  const queuedMovie=useRef<number|undefined>(undefined)
  const loading=status.state==='loading'
  const openingLocal=!opened.current&&loading&&!remote&&!item.stream&&!item.audioOnly
  // Media3 uses 'loading' for rebuffering. Desktop keeps 'playing' with a
  // separate flag. Never cover a user pause or stack two indicators.
  const buffering=(loading||playing&&!!status.buffering)&&!openingStream&&!openingLocal&&
    !panel&&!drag&&scrub==null&&!status.sample
  useEffect(()=>{
    if(!movie&&!queuedMovie.current)return
    queuedMovie.current=movie?.id
    send('queueMovie',{id:item.id,target:movie?.id||0})
  },[item.id,movie?.id,loading])
  const showThumb=!item.audioOnly&&!item.stream&&!remote&&preference('low')!=='On' && status.width<=1920 && status.height<=1080
  const speed=()=>open(guest?'Watch Party':'Playback speed')
  const pauseKey=panel==='Moments'?'pauseMoments':panel==='Playback speed'?'pauseSpeed':
    panel==='Audio'||panel==='Subtitles'||panel==='Audio & Subtitles'?'pauseTracks':
    panel==='Episodes'?'pauseEpisodes':'pauseInfo'
  const syncedCast=!!server?.following&&server.castSourceId===item.id
  const receiverAudio=syncedCast&&server?.senderMuted&&!status.sample?'Audio on Device '+server.following:''
  useEffect(()=>{if(receiverAudio)setLevel(null)},[receiverAudio])
  const canAutoPause=!sharing&&!syncedCast&&!session?.connecting&&!status.sample&&!locked&&!finished&&status.state!=='error'
  // Never reactivate the old tap-to-pause preference on a phone upgrade.
  const controlsPause=preference(mobile?'pausePhoneControls':'pauseControls')==='On'
  const wantsPause=canAutoPause&&panel!=='Cast'&&panel!=='Brightness boost'&&((engaged&&visible&&controlsPause)||
    !!panel&&panel!=='Watch Party'&&preference(pauseKey)==='On')
  function returnToFilm(){
    setAutoPause('returning')
    control('mediaPlaying',{id:status.id,value:true})
  }
  useLayoutEffect(()=>{
    if(!canAutoPause){
      if(autoPause==='held'&&locked&&!sharing&&!session?.connecting&&!finished&&!status.sample)returnToFilm()
      else if(autoPause)setAutoPause(null)
      return
    }
    if(wantsPause&&autoPause!=='held'&&(playing||autoPause==='returning')&&!status.boost){
      setAutoPause('held')
      control('mediaPlaying',{id:status.id,value:false})
    }else if(!wantsPause&&autoPause==='held')returnToFilm()
    else if(autoPause==='returning'&&playing)setAutoPause(null)
  },[canAutoPause,wantsPause,autoPause,playing,status.boost])
  const playPause=()=>{
    if(openingStream)return
    if(autoPause==='held'){engage(false);show(false);returnToFilm();return}
    if(guest&&(!hasControls||status.state==='error')){open('Watch Party');return}if(streaming&&status.state==='error')send('stop');else if(status.sample||status.state==='error')play(item);else control('pause')}
  function beginSkip(){
    // Neither an earlier surface tap nor the old hide deadline should take
    // the skip controls away between successive presses.
    window.clearTimeout(tapTimer.current)
    lastTap.current.at=0
    reveal(false)
  }
  // The native player keeps running while this overlay sleeps. A relative
  // jump must use the live clock, including any seek already in flight.
  function jump(seconds:number,silent=false){
    if(!seekable)return
    control('seekBy',{id:item.id,value:seconds*1000})
    const text=(seconds<0?'−':'+')+Math.abs(seconds)+' s'
    if(silent){
      window.clearTimeout(seekNoticeTimer.current)
      setSeekNotice({side:seconds<0?'left':'right',text})
      seekNoticeTimer.current=window.setTimeout(()=>setSeekNotice(null),720)
    }else{
      beginSkip()
      hint({seek:text})
    }
  }
  const toggleLock=()=>{lock(!locked);show(true)}
  function reveal(interaction=true){
    quietSeek.current=false
    if(interaction&&!visible&&playing&&!locked&&(!mobile||controlsPause))engage(true)
    show(true)
    window.clearTimeout(hide.current)
    if (enabled.current&&hideAfter>0) hide.current=window.setTimeout(()=>{if(enabled.current)show(false)},hideAfter)
  }
  useEffect(()=>{
    enabled.current=(playing||paused&&!locked)&&!drag&&!panel&&!status.sample&&!status.boost
    if(panel||visible||!autoPause&&(!quietSeek.current||status.state==='error'))reveal(false)
    if (device.tv&&!panel&&!finished&&!ending&&visible)
      autoFocusElement(locked?'.unlock':'.center-play',false,locked?undefined:'.transport button:enabled')
    return ()=>window.clearTimeout(hide.current)
  },[playing,paused,drag,panel,device.tv,locked,status.sample,status.boost,hideAfter])
  // Clear feedback before paint when a loader replaces it. Restart both
  // glyphs together on a quick reversal, keeping focus on the same button.
  useLayoutEffect(()=>{
    const before=previousState.current
    previousState.current=status.state
    if(buffering||autoPause||wantsPause||panel||locked||status.sample||status.boost||reduceMotion()||!((before==='playing'&&paused)||(before==='paused'&&playing))){
      pulse(null)
      return
    }
    pulse(paused?'pause':'play')
    const timer=window.setTimeout(()=>pulse(null),420)
    return ()=>window.clearTimeout(timer)
  },[status.state,paused,playing,buffering,autoPause,wantsPause,panel,locked,status.sample,status.boost])
  useEffect(()=>{
    if(!finished)return
    open(null)
    lock(false)
    if(next||inQueue)autoFocusElement(next?'[data-next]':'.postplay-actions button',true)
  },[finished])
  useEffect(()=>{
    if(!visible)engage(false)
    control('controls',{value:visible&&!locked,seeking:drag,locked})
  },[visible,locked,drag])
  function cancelGrip(){
    if(!grip.current)return
    grip.current=null
    preview(null)
    dragging(false)
  }
  useEffect(()=>{
    if(!windows)return
    if(locked||panel||!seekable||finished)cancelGrip()
    window.addEventListener('blur',cancelGrip)
    return ()=>window.removeEventListener('blur',cancelGrip)
  },[windows,locked,panel,seekable,finished])
  // A click on either section of the rail seeks once. Only a press on
  // the red thumb may become a drag. Remember a swipe even if it returns
  // to the starting point, and never commit a cancelled gesture.
  function grab(e:React.PointerEvent<HTMLDivElement>){
    if(!windows||!seekable||locked||panel||grip.current||e.button!==0||!e.isPrimary||!bar.current)return
    const {left,width}=bar.current.getBoundingClientRect()
    if(width<=0)return
    const thumb=e.target instanceof Element&&!!e.target.closest('.seek-grip')
    e.preventDefault()
    e.currentTarget.setPointerCapture(e.pointerId)
    const target=Math.round(Math.max(0,Math.min(1,(e.clientX-left)/width))*total)
    grip.current={id:e.pointerId,x:e.clientX,y:e.clientY,start:thumb?status.time:target,width,thumb,moved:false}
    if(thumb){dragging(true);preview(status.time)}
    reveal()
  }
  function slide(e:React.PointerEvent<HTMLDivElement>,commit=false){
    const g=grip.current
    if(!g||g.id!==e.pointerId)return
    const dx=e.clientX-g.x
    if(Math.max(Math.abs(dx),Math.abs(e.clientY-g.y))>=4)g.moved=true
    if(!g.thumb){
      if(!commit)return
      if(!g.moved&&seekable)control('seek',{value:g.start})
    } else {
      const value=Math.abs(dx)>=3?Math.round(Math.max(0,Math.min(total,g.start+dx/g.width*total))):g.start
      if(!commit){preview(value);return}
      if(seekable&&value!==g.start)control('seek',{value})
    }
    cancelGrip()
    reveal()
  }
  useEffect(()=>{
    if (scrub==null || !showThumb) {thumbnail(null);return}
    const id=window.setTimeout(()=>thumbnail(scrub),205)
    return ()=>window.clearTimeout(id)
  },[scrub,showThumb])
  useEffect(()=>{
    function up(e?:KeyboardEvent) {
      if(e && ![' ','Enter'].includes(e.key))return
      window.clearTimeout(holder.current)
      if(boost.current) {
        boost.current=false
        control('boost',{value:false})
      } else if(e&&keyboard.current) playPause()
      keyboard.current=false
    }
    const blur=()=>up()
    window.addEventListener('keyup',up)
    window.addEventListener('blur',blur)
    return ()=>{window.removeEventListener('keyup',up);window.removeEventListener('blur',blur)}
  })
  useEffect(()=>()=>{window.clearTimeout(holder.current);window.clearTimeout(tapTimer.current);if(boost.current)control('boost',{value:false})},[])
  const hintTimeout=useRef(0)
  const syncEdits=useRef<{key:string;target:number;at:number}|undefined>(undefined)
  useEffect(()=>()=>{window.clearTimeout(hintTimeout.current);window.clearTimeout(seekNoticeTimer.current)},[])
  function hint(value:typeof tip){
    window.clearTimeout(hintTimeout.current)
    label(value)
    hintTimeout.current=window.setTimeout(()=>label(''),950)
  }
  function volumeOnReceiver(){
    if(receiverAudio&&!volumeOpen)hint(receiverAudio)
    return !!receiverAudio
  }
  function tune(audio:boolean,delta:number){
    const key=audio?'audioDelay':'delay'
    const last=syncEdits.current
    const now=performance.now()
    const start=last?.key===key&&now-last.at<450?last.target:audio?status.audio_delay:status.delay
    const target=syncOffset(start+delta,audio?audioLimit:undefined)
    syncEdits.current={key,target,at:now}
    send(key,{value:target})
    hint((audio?'Audio':'Subtitles')+'   '+(target>0?'+':'')+target+' ms')
  }
  function hold(){
    boost.current=false
    if(guest||!seekable||preference('hold')==='Off'||locked||panel)return
    window.clearTimeout(holder.current)
    holder.current=window.setTimeout(()=>{boost.current=true;control('boost',{value:true})},390)
  }
  function release(){
    window.clearTimeout(holder.current)
    if(!boost.current)return false
    boost.current=false
    control('boost',{value:false})
    return true
  }
  useKey(e=>{
    if(grip.current){
      if(e.key==='Escape'||e.key==='BrowserBack')cancelGrip()
      return true
    }
    // Manual traversal is still available on the end screen when autoplay is off.
    const k=e.key.toLowerCase()
    const shortcuts=readShortcuts()
    const isShortcut=(action:keyof typeof shortcuts)=>shortcuts[action].toLowerCase()===k
    const assigned=!e.ctrlKey&&!e.metaKey&&!e.altKey&&!locked&&!panel
    if(volumeOpen&&!panel){
      if(k==='escape'||k==='browserback'){
        setVolumeOpen(false);setLevel(null);volumeControl.current?.querySelector('button')?.focus();return true
      }
      if(volumeControl.current?.contains(e.target as Node)&&['arrowup','arrowdown','arrowleft','arrowright'].includes(k)){
        if(receiverAudio)return true
        const value=Math.min(volumeLimit,Math.max(0,volume+(k==='arrowup'||k==='arrowright'?5:-5)))
        send('volume',{value});reveal(false);return true
      }
    }
    if(openingStream){
      if(k==='escape'||k==='browserback'||k==='mediastop'){send('stop');return true}
      if(k==='enter'&&device.tv&&!e.repeat){send('stop');return true}
      return k!=='tab'&&k!=='enter'
    }
    if((locked||guest&&!hasControls)&&k.startsWith('media'))return true
    // A user-assigned P takes priority over Previous, but remote OK still operates focused controls.
    if(assigned&&k==='p'&&isShortcut('playPause')&&!ending&&!finished){
      if(!e.repeat)playPause()
      return true
    }
    if(streaming&&!e.ctrlKey&&!panel&&!locked){
      if(k==='mediatracknext'||k==='n'||k==='mediatrackprevious'||k==='p'){
        if(!e.repeat)sharedFile(k==='mediatracknext'||k==='n'?1:-1)
        return true
      }
    }
    if(!e.ctrlKey&&!panel&&!locked&&!sharing&&!streaming&&!status.sample){
      if((k==='n'||k==='mediatracknext')&&(next||inQueue)){
        if(!e.repeat)advance()
        return true
      }
      if(k==='p'||k==='mediatrackprevious'){
        if(e.repeat)return true
        const target=previousId??item.id
        if(list&&(target!==item.id||finished))send('playList',{list:list.id,id:target,origin:item.id})
        else if(!list&&current>0)play(episodes[current-1],'restart')
        else if(finished)play(item,'restart')
        else if(seekable){control('seek',{value:0});reveal()}
        else if(previousId===item.id)advance()
        return true
      }
    }
    if(ending){
      if(e.key==='Escape'||e.key==='BrowserBack'){if(finished)send('stop');else expand();return true}
      if(e.key===' '||e.key==='MediaPlayPause'){if(finished)play(item,'restart');else expand();return true}
      return arrows(e)
    }
    if(finished&&(next||inQueue)) {
      if(e.key==='Escape'||e.key==='BrowserBack'){send('stop');return true}
      if(e.key===' '||e.key==='MediaPlayPause'){advance();return true}
      return arrows(e)
    }
    if(e.key==='Escape'||e.key==='BrowserBack'){
      if(panel)closePanel()
      else if(autoPause==='held'&&engaged){engage(false);show(false)}
      else if(locked)toggleLock()
      else if(device.tv && visible && playing)show(false)
      else send('stop',{escape:windows&&e.key==='Escape'})
      return true
    }
    if(panel){
      if(panel==='Brightness boost'&&e.target instanceof HTMLInputElement&&['arrowleft','arrowright'].includes(k)){
        pictureLight(Math.max(0,Math.min(200,nextLight.current+(k==='arrowright'?5:-5))))
        return true
      }
      if((panel==='Sleep timer'||panel==='Go to time'||panel==='Watch Party'||panel==='Shared files')&&e.target instanceof HTMLInputElement&&e.key!=='Tab'&&!['ArrowUp','ArrowDown'].includes(e.key))return false
      return arrows(e)
    }
    if(assigned&&isShortcut('fullscreen')&&device.fullscreen&&!item.audioOnly&&!status.sample){
      if(!e.repeat)send('fullscreen')
      return true
    }
    if(assigned&&isShortcut('mute')){if(!e.repeat&&!volumeOnReceiver())send('mute');return true}
    const mediaSeek=k==='mediarewind'||k==='mediafastforward'
    const horizontal=k==='arrowleft'||k==='arrowright'
    const customSeek=assigned&&(isShortcut('back10')||isShortcut('forward10'))
    const stepSeek=horizontal&&(device.tv||e.ctrlKey||e.shiftKey||e.target===bar.current)
    if(!locked&&(mediaSeek||customSeek||stepSeek)&&(!visible||!horizontal||e.target===bar.current||(!device.tv&&!(e.target instanceof HTMLInputElement)))){
      const amount=e.ctrlKey?60:e.shiftKey?3:skip
      if(!visible)quietSeek.current=true
      jump(isShortcut('back10')||k==='arrowleft'||k==='mediarewind'?-amount:amount,!visible)
      return true
    }
    reveal(false)
    if(locked){if(e.key==='Enter')toggleLock();return true}
    if(e.ctrlKey){
      if(k==='p'&&!streaming&&!sharing&&!status.sample){open('Playlists');return true}
      if(k==='b'&&seekable&&!sharing&&!streaming){open('Playback tools');return true}
      if(k==='t'&&seekable){open('Go to time');return true}
      if((k==='arrowleft'||k==='arrowright')&&seekable){jump(k==='arrowleft'?-60:60);return true}
      if(k==='arrowup'||k==='arrowdown'){
        if(volumeOnReceiver())return true
        send('volume',{value:Math.max(0,Math.min(volumeLimit,volume+(k==='arrowup'?5:-5)))})
        return true
      }
      return false
    }
    if(k==='enter'&&((paused&&!visible)||(!device.tv&&!(e.target instanceof HTMLButtonElement)&&!(e.target instanceof HTMLInputElement)))){
      if(!e.repeat)playPause()
      return true
    }
    if((k===' '&&isShortcut('playPause'))||(k==='enter'&&document.activeElement?.classList.contains('center-play')&&e.isTrusted)) {
      if(!e.repeat){keyboard.current=true;hold()}
      return true
    }
    if((k==='v'&&!item.audioOnly||k==='b'&&e.shiftKey)&&!status.sample){
      if(e.repeat)return true
      const audio=k==='b'
      const usable=(audio?status.audio:status.subtitles).filter(v=>!v.unsupported)
      const current=usable.findIndex(v=>v.selected)
      const pick=!audio&&e.shiftKey?usable.find(v=>v.id===-1):usable[(current+1)%usable.length]
      if(pick){control('track',{kind:audio?'audio':'subtitles',id:pick.id});hint(pick.name)}
      else hint(audio?'No audio tracks':'No subtitles')
      return true
    }
    if(k==='t'&&!status.sample){hint(clock(status.time)+' / '+clock(status.duration));return true}
    if(k==='home'&&seekable){control('seek',{value:0});return true}
    if((k==='pageup'||k==='pagedown')&&seekable&&status.chapters?.length){
      const chapter=k==='pagedown'?status.chapters.find(([at])=>at>status.time+500):
        [...status.chapters].reverse().find(([at])=>at<status.time-2000)
      if(chapter){control('seek',{value:chapter[0]});hint(chapter[1])}
      return true
    }
    if(k==='b'&&canShare&&seekable){showMoments();return true}
    if(!item.audioOnly&&(k==='.'||k==='e')&&device.frame&&!guest&&seekable){send('frame');return true}
    if(k==='s'&&skipCue){control('seek',{value:skipCue.at});return true}
    if(!e.shiftKey&&(k==='g'||k==='h'||(device.audioDelay&&(k==='j'||k==='k')))){
      tune(k==='j'||k==='k',k==='g'||k==='j'?-50:50)
      return true
    }
    if(!guest&&!status.boost&&['[',']','=','+','-','backspace'].includes(k)){
      const step=k==='-'?-.25:k==='+'?.25:k==='['?-.1:.1
      const value=k==='='||k==='backspace'?1:Math.max(.25,Math.min(3,Math.round((status.rate+step)*100)/100))
      control('rate',{value});hint(value+'×');return true
    }
    if(k==='mediaplaypause'){if(!e.repeat)playPause();return true}
    if(k==='mediaplay'||k==='mediapause'){
      if(!e.repeat&&(!guest||hasControls)&&!status.sample){
        if(device.platform==='android')control('mediaPlaying',{id:status.id,value:k==='mediaplay'})
        else if(k==='mediaplay'?paused:playing)playPause()
      }
      return true
    }
    if(['s','a','i','r'].includes(k)) {
      if(k==='s'&&!item.audioOnly)open('Subtitles')
      if(k==='a')open('Audio')
      if(k==='i')open('Playback info')
      if(k==='r')speed()
      return true
    }
    if(!visible && (k.startsWith('arrow')||k==='enter')){autoFocusElement('.center-play',true);return true}
    if(k==='arrowup'||k==='arrowdown'){
      if(!device.tv && !(e.target instanceof HTMLInputElement)){
        if(volumeOnReceiver())return true
        send('volume',{value:Math.max(0,Math.min(volumeLimit,volume+(k==='arrowup'?5:-5)))})
        return true
      }
    }
    return arrows(e)
  })
  function touchDown(e:React.PointerEvent) {
    if(e.button!==0||!e.isPrimary)return
    gesture.current={x:e.clientX,y:e.clientY,start:status.time,volume,brightness:brightness.current,mode:'',target:status.time}
    e.currentTarget.setPointerCapture(e.pointerId)
    hold()
  }
  function touchMove(e:React.PointerEvent) {
    if(!e.currentTarget.hasPointerCapture(e.pointerId)||boost.current||locked)return
    const g=gesture.current,x=e.clientX-g.x,y=e.clientY-g.y
    if(!g.mode&&Math.max(Math.abs(x),Math.abs(y))<(windows?6:12))return
    if(windows){
      window.clearTimeout(holder.current)
      g.mode='ignore'
      return
    }
    if(e.pointerType==='mouse')return
    window.clearTimeout(holder.current)
    if(preference('gestures')!=='On'||device.tv||status.sample)return
    if(!g.mode)g.mode=Math.abs(x)>Math.abs(y)?'seek':device.brightness&&g.x<innerWidth/2?'brightness':'volume'
    if(g.mode==='seek'&&seekable){
      g.target=Math.min(total,Math.max(0,Math.round(g.start+x/innerWidth*Math.min(total,120000))))
      label(clock(g.target))
    }else if(g.mode!=='seek'){
      const light=g.mode==='brightness'
      if(!light&&receiverAudio){if(!volumeOpen)label(receiverAudio);return}
      const n=Math.round(Math.min(light?100:volumeLimit,Math.max(light?3:0,(light?g.brightness:g.volume)-y/innerHeight*130)))
      if(g.target!==n){
        g.target=n
        send(g.mode,{value:n})
        if(light){lightReady.current=true;brightness.current=n;setLight(n)}
        label((light?'Brightness   ':'Volume   ')+n+'%')
      }
    }
  }
  function touchUp(e:React.PointerEvent) {
    if(!e.currentTarget.hasPointerCapture(e.pointerId)||release())return
    const g=gesture.current
    if(g.mode){
      if(g.mode==='seek' && seekable)control('seek',{value:g.target})
      g.mode='';label('');reveal(!mobile);return
    }
    if(locked){if(visible)show(false);else reveal();return}
    if(paused&&!visible){
      if(!mobile&&e.pointerType==='mouse')playPause()
      else reveal()
      return
    }
    // Some Android input devices report taps as mouse events.
    if(e.pointerType==='mouse'){
      if(mobile){if(visible)show(false);else reveal()}
      else if(visible)playPause()
      else reveal()
      return
    }
    if(preference('doubleTap')==='On'&&seekable){
      const now=performance.now()
      window.clearTimeout(tapTimer.current)
      if(lastTap.current.at>0&&now-lastTap.current.at<280&&Math.abs(lastTap.current.x-e.clientX)<90){
        const delta=e.clientX>innerWidth/2?skip:-skip
        jump(delta)
      }else {
        lastTap.current={at:now,x:e.clientX}
        tapTimer.current=window.setTimeout(()=>{
          lastTap.current.at=0
          label('')
          if(visible)show(false)
          else reveal()
        },280)
      }
    }else if(visible)show(false)
    else reveal()
  }
  function tracks(kind:'audio'|'subtitles',items:Track[]){
    return <>{items.map(t=><Choice key={t.id} disabled={t.unsupported} name={t.name+(t.unsupported?'  ·  Unsupported':'')} on={t.selected} action={()=>{control('track',{kind,id:t.id});open(null)}}/>)}
      {!items.length&&<p>No tracks found</p>}</>
  }
  function showPanel(name:Panel){
    const close=closePanel
    const choose=(value:number)=>{control('seek',{value});close()}
    if(name==='Episodes')return <EpisodePicker key={item.id} videos={episodes.length?episodes:[item]} current={item}
      data={!remote&&navigator.onLine&&preference('online')==='On'?titleDetail||openedDetail:null} close={close}/>
    if(name==='Audio & Subtitles')return <TrackPopup playback groups={{audio:status.audio,subtitles:status.subtitles}} close={close}
      choose={(kind,id)=>control('track',{kind,id})} settings={kind=>open(kind==='audio'?'Audio':'Subtitles')}/>
    const audio=<section className="language-list">
        {tracks('audio',status.audio)}
        {device.audioDelay&&<Sync id={item.id} audio limit={audioLimit} value={status.audio_delay} playing={playing} rate={status.rate}/>}
        <Choice name={device.stereo?'Use stereo output':'Switch audio decoder'} action={()=>{send('recoverAudio');close()}}/>
      </section>
    const captions=<section className="language-list">
        {tracks('subtitles',status.subtitles)}
        {!remote&&<Choice name="Add subtitle files" action={()=>{send('subtitle');close()}}/>}
        <Sync id={item.id} value={status.delay} playing={playing} rate={status.rate}/>
      </section>
    return <PanelView key={name} title={name} close={close} focusOnOpen={name==='Playback info'&&infoKeyboard.current}>
      {name==='Brightness boost'&&advanced&&(status.lightAvailable===false?<p>Original picture · Brightness is unavailable on this output.</p>:
        <Brightness level={light} update={pictureLight}/>)}
      {name==='Cast'&&server&&<CastControls server={server} item={item} close={close} compactTitle movieDetails
        onRequest={()=>{openingShare.current='Cast'}} closeAfterStop={()=>dismissPanel(true)}
        party={canHostStream?()=>open('Watch Party'):undefined}/>}
      {name==='Shared files'&&streaming&&status.mediaId!=null&&<SharedFiles current={status.mediaId} close={close}/>}
      {name==='Watch Party'&&(sharing?<><SessionInfo/>
        <Choice name={guest?'Leave session':'Stop sharing'} action={()=>{send('leave');close()}}/></>:
        session?.connecting?<><LoadingStatus>Starting Watch Party…</LoadingStatus>
          <Choice name="Cancel" action={close}/></>:
        liveStream&&<div className="room-options">
          {session?.message&&<p role="alert">{session.message}</p>}
          <HostGroup item={item} disabled={!canHostStream} start={chat=>{
            openingShare.current='Watch Party'
            send('shareMoment',{id:item.id,position:Math.floor(status.time),chat})
          }}/>
        </div>)}
      {name==='Playback tools'&&!sharing&&!streaming&&<PlaybackTools status={status} start={rangeStart} mark={mark} close={close}/>}
      {name==='Playlists'&&<Playlists playing active={status.listId} item={item} close={close}/>}
      {name==='Go to time'&&<JumpToTime now={time} duration={status.duration} choose={choose}/>}
      {name==='Chapters'&&status.chapters?.map(([at,title],i,list)=>
        <Choice key={i} name={clock(at)+'   ·   '+title} on={time>=at&&(i===list.length-1||time<list[i+1][0])} action={()=>choose(at)}/>)}
      {name==='Video track'&&multipleVideos&&videoTracks.map(track=>
        <Choice key={track.id} name={track.name+(track.unsupported?'  ·  Unsupported':'')}
          on={track.selected} disabled={track.unsupported} action={()=>{
            if(!track.selected)control('videoTrack',{id:track.id,item:status.id})
            close()
          }}/>)}
      {name==='Audio'&&audio}
      {name==='Audio quality'&&item.audioOnly&&<AudioQuality status={status}/>}
      {name==='Subtitles'&&captions}
      {name==='Moments'&&<div className="share-moment">
        <div className="moment-time"><time>{clock(moment)}</time>
          <span className="moment-track" aria-hidden="true"><i style={{width:moment*100/total+'%'}}/></span>
          <time>{clock(total)}</time>
        </div>
        <button data-primary className="cta light" disabled={!seekable||!!session?.connecting} onClick={shareMoment}>
          {session?.connecting?<LoadingRing/>:<Icon name="network" size={21}/>}{session?.connecting?'Starting room…':'Share with room'}
        </button>
        {requested&&session?.message?<p role="alert">{session.message}</p>:
          <p>{sharing?'Playback pauses here for everyone.':item.audioOnly?'Playback pauses here. Guests can access the full audio file.':'Playback pauses here. Guests can access the full video.'}</p>}
      </div>}
      {name==='Playback speed'&&<RatePicker setRate={value=>control('rate',{value})} value={status.rate} close={close}/>}
      {name==='Sleep timer'&&<SleepTimer id={item.id} seconds={status.sleepSeconds||0} close={close}/>}
      {name==='Picture size'&&<>
        {sizes.map((size,index)=><Choice key={size} name={size} on={index===(status.pictureSize??0)}
          action={()=>{control('fit',{id:status.id,value:index});close()}}/>)}
        <p className="size-help">Fit keeps the whole picture. Fill crops the edges. Stretch fills the screen by changing proportions.</p>
        <p className="size-help">Only on this device for this video.</p>
      </>}
      {name==='Playback info'&&<>
        <PlaybackSummary status={status}/>
        <button className="choice open-controls" onClick={()=>open('Controls')}>Controls<Icon name="right" size={17}/></button>
      </>}
      {name==='Controls'&&<>
        {sharedIndex>=0&&<>
          <Choice name="Shared files" action={()=>open('Shared files')}/>
          <Choice name="Play from beginning" action={()=>sharedFile(0)}/>
          {sharedIndex>0&&<Choice name="Previous file" action={()=>sharedFile(-1)}/>}
        </>}
        {!remote&&!status.sample&&<Choice name={'Sleep timer'+(status.sleepSeconds?'  ·  '+clock(status.sleepSeconds*1000):'')} action={()=>open('Sleep timer')}/>}
        {!sharing&&!streaming&&seekable&&<Choice name="Playback tools" action={()=>open('Playback tools')}/>}
        {!sharing&&!streaming&&!status.sample&&<Choice name="Playlists" action={()=>open('Playlists')}/>}
        {(sharing||canHostStream)&&<Choice name="Watch Party" action={()=>open('Watch Party')}/>}
        {multipleVideos&&<Choice name="Video track" action={()=>open('Video track')}/>}
        {!item.audioOnly&&!status.sample&&<Choice name={'Picture size  ·  '+sizes[status.pictureSize??0]} action={()=>open('Picture size')}/>}
        {seekable&&<Choice name="Go to time" action={()=>open('Go to time')}/>}
        {seekable&&!!status.chapters?.length&&<Choice name="Chapters" action={()=>open('Chapters')}/>}
        {device.scene&&series&&seekable&&!guest&&!status.sample&&status.width>0&&
          <Choice name="Use this scene as series artwork" action={()=>{send('scene',{id:item.id,position:Math.round(time)});close()}}/>}
        {device.snapshot&&!remote&&!status.sample&&status.width>0&&<Choice name="Save video frame" action={()=>{send('snapshot');close()}}/>}
        {!item.audioOnly&&device.frame&&!guest&&seekable&&<Choice name="Step one frame" action={()=>send('frame')}/>}
        {device.share&&!item.stream&&!remote&&!status.sample&&<Choice name={item.audioOnly?'Share audio':'Share video'} action={()=>{send('share');close()}}/>}
      </>}
    </PanelView>
  }
  function position(e:React.PointerEvent<HTMLInputElement>) {
    const b=e.currentTarget.getBoundingClientRect()
    return Math.round(Math.max(0,Math.min(1,(e.clientX-b.left)/b.width))*total)
  }
  const centerPlay=()=>{
    if (boost.current){release();return}
    playPause()
  }
  const nextButton=next&&<button data-next className={'cta light next-episode'+(countdown?' advancing':'')}
      aria-label={countdown?'Play next episode now':'Next Episode'}
      style={countdown?{'--elapsed':Math.max(0,1-remaining/windowMs)} as React.CSSProperties:undefined}
      onClick={advance}><Icon name="play"/><span>Next Episode</span>
      {countdown&&<strong className="episode-seconds">{secondsLeft}</strong>}
    </button>
  const watchButton=(countdown||canStay)&&<button className="cta secondary watch-ending" onClick={expand}>{item.audioOnly?'Keep listening':'Watch Credits'}</button>
  if(ending)return <Ending item={item} ended={finished} expand={expand}/>
  if(finished&&(next||inQueue))return <main className="player postplay">
    <div className="postplay-actions">
      <button className="cta secondary" onClick={()=>send('stop')}>Back</button>
      <button className="cta secondary" onClick={()=>list?
        send('playList',{list:list.id,id:item.id,origin:item.id}):play(item,'restart')}>
        {series?'Replay episode':'Play again'}
      </button>
      {nextButton}
    </div>
  </main>
  const roomButton=streaming&&sharedIndex>=0?
    <button onClick={()=>open('Shared files')} aria-label="Shared files">
      <Icon name="folder"/><span>Shared files</span>
    </button>:canHostStream?
    <button onClick={()=>open('Watch Party')} aria-label="Watch Party">
      <Icon name="network"/><span>Watch Party</span>
    </button>:canShare&&seekable&&
    <button onClick={showMoments} aria-label="Moments">
      <Icon name="pin"/><span>Moments</span>
    </button>
  const fullscreen=!device.fullscreen&&!windows&&!item.audioOnly&&!status.sample?
    <button aria-label="Picture size" title="Picture size" className="fullscreen-action" onClick={()=>open('Picture size')}><Icon name="fit"/></button>:
    device.fullscreen&&<button aria-label="Fullscreen" title="Fullscreen" className="fullscreen-action"
    onClick={()=>send('fullscreen')}><Icon name="fullscreen"/></button>
  const utilityTools=<div className="end-tools" onClickCapture={e=>{
    if(windows&&e.target instanceof Element&&e.target.closest('button[aria-label="Playback info"]'))
      infoKeyboard.current=e.detail===0
  }}>
    {!status.sample&&<div className="player-volume" ref={volumeControl}>
      <button type="button" className="tool lens volume-toggle" aria-label="Volume" aria-expanded={volumeOpen}
        aria-controls="player-volume-rail" onClick={()=>{setVolumeOpen(!volumeOpen);setLevel(null);reveal(false)}}>
        <Icon name={receiverAudio||volume===0?'muted':'volume'}/>
      </button>
      <div id="player-volume-rail" className="volume-rail" inert={!volumeOpen}>
        {receiverAudio?<span role="status">{receiverAudio}</span>:<>
        <Tool name={volume===0?'muted':'volume'} label={volume===0?'Unmute':'Mute'} click={()=>{setLevel(null);send('mute');reveal(false)}}/>
        <input aria-label="Video volume" type="range" min="0" max={volumeLimit} value={volume} aria-valuetext={volume+'%'}
          style={{'--amount':volume*100/volumeLimit+'%'} as CSSProperties}
          onChange={e=>{const value=Number(e.currentTarget.value);setLevel(value);send('volume',{value});reveal(false)}}
          onPointerUp={()=>setLevel(null)} onPointerCancel={()=>setLevel(null)} onKeyUp={()=>setLevel(null)} onBlur={()=>setLevel(null)}/>
        <output data-high={volume>100}>{volume}%</output>
        </>}
      </div>
    </div>}
    {advanced&&<Tool name="sun" label="Brightness boost" click={()=>open('Brightness boost')}/>}
    {canPip&&<Tool name="pip" label="Picture-in-picture" click={()=>control('pip',{id:item.id})}/>}
    <Tool name="more" label="Playback info" click={()=>open('Playback info')}/>
    {canCast&&<Tool name="cast" label={casting?'Casting':'Cast'} style={casting?'is-casting':''} click={()=>open('Cast')}/>}
    <Tool name="lock" label="Lock controls" click={toggleLock}/>
    <Tool name="close" label={closeLabel} click={()=>send('stop')}/>
  </div>
  if(openingStream)return <main className="player stream-stage-player" onContextMenu={e=>e.preventDefault()}>
    <OpeningFrame item={item} message={status.openingMessage||'Opening stream…'}/>
    <Tool name="close" label={closeLabel} click={()=>send('stop')} style="lens stream-stop"/>
  </main>
  const quality=item.audioOnly&&!status.sample&&<button className="quality-toggle" aria-label="Audio quality" onClick={()=>open('Audio quality')}>
    <Icon name="settings" size={19}/><span>Audio quality</span></button>
  const overlays=visible&&!locked
  const speedBadge=status.boost?'▶▶  2×':status.sample?'Preview':''
  return <main data-episodes={panel==='Episodes'||undefined} className={'player '+(item.audioOnly?'is-audio ':'')+'cinema '+(overlays?'shown ':'hidden ')+(drag?'scrubbing ':'')+(buffering?'buffering':'')}
    onPointerMove={e=>{if(e.pointerType==='mouse'&&!panel)reveal(false)}}
    onWheel={e=>{if(!panel&&!locked){if(volumeOnReceiver())return;send('volume',{value:Math.max(0,Math.min(volumeLimit,volume-Math.sign(e.deltaY)*5))});reveal(false)}}}
    onContextMenu={e=>e.preventDefault()}>
    {item.audioOnly&&<Listening title={item.title} status={status} covered={!!panel}/>}
    {buffering&&<div className="buffering-indicator" role="status" aria-label="Loading"><LoadingRing className="playback-loader"/></div>}
    {openingLocal&&<OpeningFrame item={item}/>}
    <div className="surface" onPointerDown={touchDown} onPointerMove={touchMove}
      onPointerCancel={()=>{release();label('')}} onPointerUp={touchUp}/>
    {locked&&visible&&<Tool name="lock" label="Unlock controls" style="unlock lens" click={toggleLock}/>}
    {!item.audioOnly&&paused&&!autoPause&&!wantsPause&&!locked&&!panel&&!drag&&!status.sample&&!status.boost&&
      <PauseTitle item={item} detail={remote?null:titleDetail||openedDetail}/>}
    <div className="transport" data-auto-pause={!!autoPause||wantsPause||undefined} aria-hidden={!overlays||!!panel} inert={!!panel} data-picking={!!panel||undefined}>
      <header className="cinema-top">
        <div className="cinema-heading">
          <b className="cinema-title">{series?code(item)+'   ':''}{item.title}</b></div>
        {utilityTools}
      </header>
      {!item.audioOnly&&!advanced&&!status.sample&&device.brightness&&<div className="side-control">
        <Icon name="sun" size={21}/>
        <div className="vertical-range">
          <input type="range" min={3} max={100} aria-label="Brightness" value={lightLevel}
            style={{'--amount':lightLevel+'%'} as CSSProperties}
            onChange={e=>{
              const value=Number(e.target.value)
              lightReady.current=true;brightness.current=value;setLight(value)
              send('brightness',{value});reveal(false)
            }}/>
        </div>
      </div>}
      <div className="transport-center" hidden={openingLocal}>
        <button className="skip" disabled={!seekable} onPointerDown={beginSkip} onClick={()=>jump(-skip)} aria-label={'Back '+skip+' seconds'}><Skip seconds={skip}/></button>
        <button disabled={openingStream} aria-label={status.sample?'Play full video':playing?'Pause':'Play'} className={'center-play'+(flash?' flashing':'')}
          onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);hold()}}
          onPointerUp={()=>{window.clearTimeout(holder.current);centerPlay()}} onPointerCancel={release}
          onClick={e=>{if(e.detail===0)playPause()}}>
          <Icon key={playing?'pause':'play'} name={playing&&!status.sample?'pause':'play'} size={56}/>
          {flash&&!buffering&&!autoPause&&!wantsPause&&<span className="transport-flash" key={flash} aria-hidden="true"><Icon name={flash} size={56}/></span>}
        </button>
        <button className="skip" disabled={!seekable} onPointerDown={beginSkip} onClick={()=>jump(skip)} aria-label={'Forward '+skip+' seconds'}><Skip seconds={skip} forward/></button>
      </div>
      <div className="transport-end">
        <div className="video-line">
          <div className={'seek-rail'+(windows?' precise-seek':'')} style={{'--amount':progress+'%'} as CSSProperties}
            onPointerDown={grab} onPointerMove={e=>slide(e)} onPointerUp={e=>slide(e,true)}
            onPointerCancel={cancelGrip} onLostPointerCapture={cancelGrip}>
            {scrub!=null&&<div className="scrub-frame" style={{left:'clamp(90px,'+progress+'%,100% - 90px)'}}>
              {frame!=null&&Math.abs(frame-scrub)<1000&&<img key={frame} alt="" src={'./art/'+item.id+'/at-'+frame} onError={e=>{e.currentTarget.hidden=true}}/>}
              <b>{clock(scrub)}</b>
            </div>}
            {windows?<input type="range" aria-label="Seek" aria-valuetext={clock(time)} ref={bar} min="0" max={total}
              value={time} disabled={!seekable} onChange={e=>{if(seekable&&!grip.current)control('seek',{value:Number(e.currentTarget.value)})}}/>:
              <input type="range" aria-label="Seek" aria-valuetext={clock(time)} ref={bar} min="0" max={total} value={time} disabled={!seekable}
                onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);dragging(true);preview(position(e))}}
                onPointerMove={e=>{if(drag||e.pointerType==='mouse')preview(position(e))}}
                onPointerUp={e=>{control('seek',{value:position(e)});preview(null);dragging(false);reveal()}}
                onPointerCancel={()=>{preview(null);dragging(false)}} onPointerLeave={()=>{if(!drag)preview(null)}}
                onChange={e=>{if(drag)preview(Number(e.currentTarget.value))}}/>}
            {seekable&&<span className="seek-grip" aria-hidden="true"/>}
          </div>
          {overlays&&(countdown||canStay)&&<>{watchButton}{nextButton}</>}
          <time className="remaining" aria-label="Time remaining">−{clock(countdown?secondsLeft*1000:Math.max(0,total-time))}</time>
        </div>
        {!status.sample?<footer className="cinema-bar">
          {roomButton}
          {quality}
          <button onClick={speed} aria-label="Playback speed"><Icon name="speed"/><span>Speed ({status.rate}×)</span></button>
          {item.audioOnly?<button aria-label="Audio" onClick={()=>open('Audio')}><Icon name="audio"/><span>Audio</span></button>:
            <button aria-label="Audio & Subtitles" onClick={()=>open('Audio & Subtitles')}><Icon name="subtitles"/><span>Audio &amp; Subtitles</span></button>}
          {series&&!sharing&&!streaming&&<button onClick={()=>open('Episodes')} aria-label="Episodes"><Icon name="episodes"/><span>Episodes</span></button>}
          {next&&!guest&&<button aria-label="Next episode" onClick={advance}><Icon name="next"/><span>Next Episode</span></button>}
          {fullscreen}
        </footer>:<footer>
          {roomButton}
          {quality}
          <button className="lens" onClick={()=>play(item)}>Play full video</button>
          <time>{clock(time)}<span> / {clock(status.duration)}</span></time>
        </footer>}
      </div>
      {sharing&&<button className="party-shortcut" onClick={()=>open('Watch Party')}><Icon name="network" size={18}/>Watch Party</button>}
      {status.message&&<p className="play-error">{status.message}</p>}
      {item.stream&&status.state==='error'&&<button className="choice stream-retry" onClick={()=>reviewStream(item.id)}>Review stream options</button>}
    </div>
    {skipCue&&playing&&!panel&&!locked&&!nearEnd&&<button className="cta light skip-cue"
      onClick={()=>control('seek',{value:skipCue.at})}>{skipCue.name}</button>}
    {(countdown||canStay)&&!overlays&&<>{watchButton}{nextButton}</>}
    {finalPrompt&&<div className={'end-invite'+(overlays?' above':'')}>
      <button className="cta secondary" onClick={expand}>Watch to end</button>
      <button className="cta light" onClick={()=>more(true)}>More to watch<Icon name="right" size={19}/></button>
    </div>}
    {typeof tip==='object'?<div className="speed-badge seek-delta" role="status">{tip.seek}</div>:
      (speedBadge||tip)&&<div className="speed-badge">{tip||speedBadge}</div>}
    {seekNotice&&<div className={'seek-notice '+seekNotice.side} role="status" aria-live="polite">{seekNotice.text}</div>}
    {panel&&showPanel(panel)}
  </main>
}
