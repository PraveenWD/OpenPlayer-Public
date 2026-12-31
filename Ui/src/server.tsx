import {LoadingRing,LoadingStatus} from './loading'
import {useContext,useEffect,useLayoutEffect,useRef,useState} from 'react'
import {Icon} from './icons'
import {Art,SeasonTabs} from './library'
import {episodeAvailability,localEpisodeGroups,seasonEpisodeCounts} from './local-episodes'
import {clock,code,progress,send,useHost,type Library,type LocalServerState,type ServerMedia,type Video} from './native'
import {ReviewFrame,ReviewStrip,fileSize} from './review-strip'
import {CastControls,castMedia,prepareChime,ShareListHeader,TitleChoices} from './cast'
import {PairForm} from './pair-form'
import './server.css'

// Watch Party shares one clock. Local Server only shares read-only media.
export function useSharing(){
  const server=useHost('server')
  const party=useHost('party')
  const busy=!!server&&(server.role!=='off'||!!server.connecting||!!server.scanning||!!server.folders?.length)
  return {server,busy,canServe:!!server&&(!party||party.role==='off'&&!party.connecting)}
}

export function shareEpisodes(library:Library,item:Video):Video[]{
  return localEpisodeGroups(library,true).get(item.id)??[]
}

export function SharePreview({item,episodes=0,file,replacement=false}:{
  item:Video;episodes?:number;file?:ServerMedia;replacement?:boolean
}){
  const replaced=replacement&&file
  // A review or replacement may be missing a display name while the other
  // side still has it. Prefer the selected title and only fall back to actual
  // metadata from the reviewed file (or the original selection).
  const catalogTitle=item.title?.trim()
  const reviewedTitle=file?.title?.trim()
  const title=replaced?(reviewedTitle||catalogTitle):(catalogTitle||reviewedTitle)
  return <>
    <div className="title-picture share-context-art share-preview" aria-hidden="true">
      {!replaced&&<Art key={item.id} item={item} kind="hero" eager/>}
      {file&&(replaced||!file.audioOnly)&&<ReviewFrame key={file.reviewId} file={file} overlay={!replaced}/>}
      {!episodes&&!item.audioOnly&&!item.stream&&!replaced&&item.duration>0&&<div className="share-progress">
        <span><i style={{width:(item.finished?100:progress(item))+'%'}}/></span><b>{clock(item.duration)}</b>
      </div>}
      {!!episodes&&<b className="share-episode-badge">{episodes} ep</b>}
    </div>
    <strong dir="auto" className="share-preview-title" title={title}>{title}</strong>
    {episodes>0?<span className="share-sr">{episodes} {episodes===1?'episode':'episodes'}</span>:
      !replaced&&item.duration>0&&<span className="share-sr">{clock(item.duration)}</span>}
  </>
}

function ShareEpisodeChoices({episodes,picked,toggle,all,initial}:{
  episodes:Video[];picked:number[];toggle:(id:number)=>void;all:()=>void;initial:number
}){
  const [season,change]=useState(initial)
  const seasonCounts=seasonEpisodeCounts(episodes)
  const seasons=[...seasonCounts.keys()]
  const selectedSeason=seasonCounts.has(season)?season:seasons[0]
  const seasonEpisodes=episodes.filter(v=>(v.season??1)===selectedSeason)
  return <section className="share-episodes" aria-label="Choose episodes to share">
    <SeasonTabs values={seasons} season={selectedSeason} counts={seasonCounts} select={change}/>
    <div className="share-episode-count">
      <div className="share-episode-summary">
        <small className="local-episode-availability" role="status">{episodeAvailability(seasonEpisodes.length,episodes.length)}</small>
        <output>{picked.length} selected</output>
      </div>
      <button type="button" className="server-secondary" aria-pressed={picked.length===episodes.length}
        disabled={episodes.length>128} onClick={all}>Select all</button>
    </div>
    {episodes.length>128&&<p>Select up to 128 episodes.</p>}
    <div className="share-episode-list" role="group" aria-label="Episodes in this season">
      {seasonEpisodes.map(v=>{
        const checked=picked.includes(v.id)
        return <button key={v.id} type="button" className="server-entry" aria-pressed={checked}
          disabled={!checked&&picked.length>=128} aria-label={'Select '+code(v)} aria-describedby={v.duration>0?'share-episode-runtime-'+v.id:undefined} onClick={()=>toggle(v.id)}>
          <span className="share-episode-tick">{checked&&<Icon name="check" size={18}/>}</span>
          <strong>Episode {v.episode}</strong>
          {v.duration>0&&<small id={'share-episode-runtime-'+v.id}>{clock(v.duration)}</small>}
        </button>
      })}
    </div>
  </section>
}

function Catalog({items,guest=false,current,close,managing=false}:{items:ServerMedia[];guest?:boolean;current?:number;close?:()=>void;managing?:boolean}){
  const [confirm,ask]=useState<number>()
  const [folder,select]=useState('')
  const [text,search]=useState('')
  const groups=[...new Set(items.map(v=>v.folder))].filter(Boolean)
  const active=groups.includes(folder)?folder:''
  const query=text.trim().normalize().toLocaleLowerCase()
  const result=items.filter(v=>(!active||active===v.folder)&&(!query||
    (v.title+' '+v.folder).normalize().toLocaleLowerCase().includes(query)))
  return <>
    {guest&&<label className="server-search"><Icon name="search" size={18}/>
      <input className="query" type="search" value={text} placeholder="Search shared files" maxLength={100}
        autoComplete="off" aria-label="Search shared files" onChange={e=>search(e.currentTarget.value)}/></label>}
    {guest&&groups.length>1&&<div className="server-groups" aria-label="Shared folders">
      {['',...groups].map(name=><button key={name} aria-pressed={name===active}
        onClick={()=>select(name)}>{name||'All'}</button>)}
    </div>}
    <div className="server-results">
      {result.map(v=>{
        const row=<><span className="server-kind"><Icon name={v.audioOnly?'audio':'episodes'} size={20}/></span>
          <span><strong dir="auto">{v.title}</strong><small dir="auto">{[v.folder,v.audioOnly?'Audio':'Video',fileSize(v.bytes)].filter(Boolean).join(' · ')}</small></span></>
        return guest?<button className="server-file" data-server-id={v.id} key={v.id}
          aria-label={(current===v.id?'Now playing ':'Play ')+v.title} aria-current={current===v.id?true:undefined}
          onClick={()=>{
            if(current!==v.id)send('serverPlay',current?{id:v.id,previous:current}:{id:v.id})
            close?.()
          }}>{row}<Icon name={current===v.id?'check':'play'} size={16}/></button>:
          <div key={v.id}>
            <div className="server-file">{row}
              {managing&&<button className="server-manage" aria-label={'Stop sharing '+v.title}
                onClick={()=>ask(v.id)}>Remove</button>}</div>
            {managing&&confirm===v.id&&<div className="server-confirm">
              <p>{items.length===1?'End sharing for everyone?':'Guests will lose access to this file.'}</p>
              <div><button className="server-secondary" onClick={()=>ask(undefined)}>Cancel</button>
                <button className="cta light" onClick={()=>{ask(undefined);send('serverUnshare',{id:v.id})}}>Confirm removal</button></div>
            </div>}
          </div>
      })}
      {!result.length&&<p role="status">{items.length?'No matching titles.':'No shared files.'}</p>}
    </div>
  </>
}

function FindServer({server,reset,joining,receive=false}:{server:LocalServerState;reset:()=>void;joining:()=>void;receive?:boolean}){
  const rooms=server.rooms||[]
  const [selection,select]=useState('')
  const room=rooms.includes(selection)?selection:rooms.length===1?rooms[0]:''
  function scan(){
    select('')
    send('serverScan')
  }
  return <>
    <div className="nearby-header"><h3>Nearby servers</h3>
      <button disabled={!!server.scanning} onClick={scan}>Refresh</button></div>
    {server.scanning?<LoadingStatus>Searching this Wi-Fi…</LoadingStatus>:!rooms.length?
      <p role="status">No servers found. Connect both devices to the same Wi-Fi or hotspot, start sharing on the other device, then refresh.</p>:
      rooms.map(id=>{
        const mode=receive?server.roomModes?.[id]:undefined
        const label=mode==='audio'?'Audio only':mode==='video'?'Video and audio':undefined
        return <button data-primary className="choice server-room-choice" key={id} aria-pressed={room===id}
          onClick={()=>select(id)}>Open Player · {id}
          {label&&<span className="server-room-mode" role="img" aria-label={label}>
            {mode==='video'&&<Icon name="videoCamera" size={17}/>}<Icon name="note" size={17}/>
          </span>}
          {room===id&&<span className="server-select-dot" aria-hidden="true"/>}
        </button>
      })}
    {!!room&&!server.scanning&&<PairForm key={room} room={room} disabled={!!server.connecting} connect={code=>{
      joining()
      send('serverJoin',{room,code})
    }}/>}
    <button className="server-secondary" onClick={reset}>Back</button>
  </>
}

function NearbyShare({server,back,close,cancel}:{server:LocalServerState;back:()=>void;close:()=>void;cancel:()=>void}){
  const party=useHost('party')
  const nearby=useHost('nearby')
  const [phase,stage]=useState<'local'|'party'|'ready'>('local')
  const [selection,select]=useState('')
  const [partyReady,showParty]=useState(false)
  const localBefore=useRef(server)
  const partyBefore=useRef(nearby)
  const partyJoining=useRef(false)
  function refresh(){
    select('')
    showParty(false)
    localBefore.current=server
    stage('local')
    send('serverScan')
  }
  useEffect(()=>{send('serverScan')},[])
  useEffect(()=>{
    if(phase==='local'&&server!==localBefore.current&&!server.scanning&&!server.connecting&&server.role==='off'){
      partyBefore.current=nearby
      stage('party')
      send('discover')
    }else if(phase==='party'&&nearby!==partyBefore.current&&!nearby?.scanning){
      showParty(true)
      stage('ready')
    }
  },[phase,server,nearby])
  useEffect(()=>{
    if(partyJoining.current&&party?.role==='guest'){partyJoining.current=false;close()}
  },[party?.role,close])
  const rooms=[
    ...(!server.scanning?(server.rooms||[]).filter(id=>!server.roomModes?.[id]).map(id=>({id,party:false,key:'local:'+id})):[]),
    ...(partyReady?(nearby?.rooms||[]).map(id=>({id,party:true,key:'party:'+id})):[])
  ]
  const room=rooms.find(row=>row.key===selection)||(!selection&&rooms.length===1?rooms[0]:undefined)
  const searching=phase!=='ready'||!!server.scanning||!!nearby?.scanning
  if(server.connecting)return <><LoadingStatus>Connecting to Local Share.</LoadingStatus>
    <button className="server-secondary" data-primary onClick={cancel}>Cancel</button></>
  if(party?.connecting)return <><LoadingStatus>Connecting to Watch Party.</LoadingStatus>
    <button className="server-secondary" onClick={()=>{partyJoining.current=false;send('leave')}}>Cancel</button></>
  return <>
    {server.message&&!room?.party&&<p role="alert">{server.message}</p>}
    <div className="nearby-header"><h3>Nearby servers</h3>
      <button disabled={searching} onClick={refresh}>Refresh</button></div>
    {!rooms.length&&(searching?<LoadingStatus>Searching this Wi-Fi.</LoadingStatus>:
      <p role="status">No servers or Watch Parties found. Use the same Wi-Fi or hotspot and refresh.</p>)}
    {rooms.map(row=><button data-primary className="choice server-room-choice" key={row.key}
      aria-pressed={room?.key===row.key} aria-label={'Open Player · '+row.id+' · '+(row.party?'Watch Party':'Local Share')}
      onClick={()=>select(row.key)}>
      <span>Open Player · {row.id}</span>
      <small className="nearby-service-badge">{row.party?'Watch Party':'Local Share'}</small>
      {room?.key===row.key&&<span className="server-select-dot" aria-hidden="true"/>}
    </button>)}
    {room&&<PairForm key={room.key} room={room.id} party={room.party} disabled={!!server.connecting}
      connect={code=>{
        if(room.party)partyJoining.current=true
        send(room.party?'join':'serverJoin',{room:room.id,code})
      }}/>}
    {room?.party&&party?.message&&partyJoining.current&&<p role="alert">{party.message}</p>}
    <button className="server-secondary" data-finder-back onClick={back}>Back</button>
  </>
}
export function LocalServer({receive=false,castSession=false,discover=false,initialTitle,close=()=>{},back=close}:{
  receive?:boolean;castSession?:boolean;discover?:boolean;initialTitle?:Video;close?:()=>void;back?:()=>void
}){
  const server=useHost('server')
  const library=useHost('library')
  const device=useHost('device')
  const [choosing,choose]=useState(false)
  const [shareQuery,searchShare]=useState('')
  const shareHeader=useContext(ShareListHeader)
  const [single,select]=useState(initialTitle)
  const [replacement,replace]=useState(false)
  const [pickedEpisodes,pickEpisodes]=useState<number[]>([])
  const [reviewedEpisodes,reviewEpisodes]=useState<number[]>([])
  const episodes=single?shareEpisodes(library,single):[]
  const [interrupted,interrupt]=useState(false)
  const [finding,find]=useState(receive||discover)
  const joining=useRef(false)
  const scanned=useRef(false)
  useEffect(()=>{
    if(castSession&&!castMedia(server))close()
  },[castSession,server,close])
  useEffect(()=>{
    if(!receive||!server)return
    if(!scanned.current&&server.role==='off'&&!server.connecting){
      scanned.current=true;send('serverScan')
    }
    const film=castMedia(server)
    if(receive&&joining.current&&server.role==='guest'&&film){
      joining.current=false
      send('serverPlay',{id:film.id})
      close()
    }
  },[receive,server,close])
  const root=useRef<HTMLDivElement>(null)
  const role=server?.role
  const items=server?.items||[]
  const folders=server?.folders||[]
  const reviewing=folders.length>0
  // A background transition can revoke an unfinished review. Give the user
  // a way to retry without reopening the share sheet or starting a server.
  useEffect(()=>{
    interrupt(false)
    if(!single||episodes.length>0||role!=='off'||reviewing||server?.connecting||server?.message)return
    const timer=window.setTimeout(()=>interrupt(true),3500)
    return ()=>window.clearTimeout(timer)
  },[single,episodes.length,role,reviewing,server?.connecting,server?.message])
  const reset=()=>{if(discover)back();else if(receive)close()}
  const leave=()=>{joining.current=false;find(receive||discover);send('serverLeave')}
  useEffect(()=>{
    if(role==='host'||role==='guest'){find(false);select(undefined);replace(false);pickEpisodes([]);reviewEpisodes([])}
    if(role!=='off')choose(false)
    if(!root.current||root.current.closest('[inert]'))return
    const scroller=root.current.closest('.panel-content')
    if(scroller)scroller.scrollTop=0
    if(document.body.dataset.remote==='true'){
      const choices=root.current.querySelector('.share-episodes')
      if(choices?.contains(document.activeElement))return
      const primary=choices?.querySelector<HTMLElement>('.share-episode-list button[aria-pressed=true]:not(:disabled)')||
        choices?.querySelector<HTMLElement>('.share-episode-list button:not(:disabled)')||
        root.current.querySelector<HTMLElement>('[data-primary]:not(:disabled),[data-server-id]')
      primary?.focus({preventScroll:true})
    }
  },[role,reviewing,server?.connecting,server?.scanning,server?.pending?.folder.id,finding,choosing,single,interrupted])
  const backToTitles=()=>{
    if(server?.connecting||reviewing||server?.message||reviewedEpisodes.length||(single&&!episodes.length))send('serverClear')
    select(undefined)
    replace(false)
    pickEpisodes([])
    reviewEpisodes([])
  }
  const backToTitlesRef=useRef(backToTitles)
  backToTitlesRef.current=backToTitles
  const titleReview=!!single||reviewing||!!server?.connecting
  const episodeReady=!!server?.episodeReview&&!server.connecting&&items.length===reviewedEpisodes.length&&
    reviewedEpisodes.length>0&&items.every(v=>v.reviewId)
  const episodePick=episodes.length>0&&!episodeReady&&!server?.connecting
  useLayoutEffect(()=>{
    const libraryReview=choosing&&titleReview
    if((!libraryReview&&!episodePick)||role!=='off'||!shareHeader)return
    shareHeader(libraryReview?()=>backToTitlesRef.current():null,{
      localShare:libraryReview?'review':undefined,localEpisodePick:episodePick
    })
    return ()=>shareHeader(null)
  },[choosing,titleReview,episodePick,role,shareHeader])
  const cancelTitle=choosing?backToTitles:close
  if(!server)return null
  if(castSession&&!castMedia(server))return null
  if(role==='host'&&castMedia(server))return <CastControls server={server} close={close}/>
  // Keep this route isolated while the native side resolves a library ID.
  // In particular no folder action can appear under a second tap or Enter.
  if(single&&role==='off'&&episodes.length){
    const eligible=episodes.map(v=>v.id)
    const selected=eligible.filter(id=>pickedEpisodes.includes(id))
    const ready=episodeReady
    function prepare(){
      if(!selected.length||server!.connecting||reviewing)return
      reviewEpisodes(selected)
      send('serverShareEpisodes',{ids:selected})
    }
    return <div className="server title-pop title-share-preview series-review" data-selecting={episodePick} data-from-share-library={choosing||undefined} ref={root}>
      <SharePreview item={single} episodes={episodes.length}/>
      {server.message&&<p role="alert">{server.message}</p>}
      {ready?<p>{reviewedEpisodes.length} {reviewedEpisodes.length===1?'episode':'episodes'} selected. Paired devices can read these entire files.</p>:
        server.connecting?<LoadingStatus>Preparing selected episodes.</LoadingStatus>:
        <ShareEpisodeChoices episodes={episodes} picked={selected} initial={single.season??1}
          toggle={id=>pickEpisodes(previous=>previous.includes(id)?previous.filter(v=>v!==id):[...previous,id])}
          all={()=>pickEpisodes(selected.length===episodes.length?[]:eligible)}/>}
      <div className="title-options share-confirm-actions">
        {ready?<button data-primary className="cta light" onClick={()=>send('serverStartEpisodes',{reviewIds:items.map(v=>v.reviewId)})}>Start sharing</button>:
          <button data-primary className="cta light" disabled={server.connecting||reviewing||!selected.length} onClick={prepare}>Continue</button>}
        <button className="server-secondary" onClick={cancelTitle}>Cancel</button>
      </div>
    </div>
  }
  if(single&&role==='off'){
    const file=folders.length===1&&items.length===1?items[0]:undefined
    const ready=!!file?.reviewId&&!server.connecting
    const failure=!server.connecting&&(server.message||(interrupted&&!file?'Selection interrupted. Check the file again.':undefined))
    const directMovie=device?.platform==='windows'&&!choosing&&initialTitle?.id===single.id
    const preview=<>
      <SharePreview item={single} file={file} replacement={replacement}/>
      {ready&&<p>Paired devices can read this entire file.</p>}
      {failure?<p role="status">{failure}</p>:
        !ready&&<LoadingStatus>{server.message||(server.connecting?'Preparing file…':'Checking selection…')}</LoadingStatus>}
      {!file&&failure&&device?.platform==='android'&&device.pick&&
        <button className="server-secondary" onClick={()=>{replace(true);send('serverPickFile')}}>Choose file</button>}
    </>
    return <div className="server title-pop title-share-preview single-review" data-direct-movie-review={directMovie||undefined} ref={root}>
      {directMovie?<div className="direct-movie-review-scroll" tabIndex={0} role="region" aria-label="Movie review details">
        {preview}
      </div>:preview}
      <div className="title-options share-confirm-actions">
        {ready?<button className="cta light" data-primary onClick={()=>send('serverStart',{reviewId:file.reviewId})}>Start sharing</button>:
          failure&&<button className="cta light" data-primary
            onClick={()=>{replace(false);send('serverShareTitle',{id:single.id})}}>Try again</button>}
        <button className="server-secondary" onClick={cancelTitle}>Cancel</button>
      </div>
    </div>
  }
  if(choosing&&!reviewing&&role==='off'&&!server.connecting)return <div ref={root}>
    {server.message&&<p role="alert">{server.message}</p>}
    <TitleChoices share items={library.items.filter(v=>!v.stream&&!v.hidden&&v.id>0&&v.id!==2147483647)}
      queryText={shareQuery} changeQuery={searchShare}
      browse={device?.pick?()=>send('serverPickFile'):undefined}
      back={()=>{searchShare('');choose(false)}}
      pick={item=>{select(item);if(!shareEpisodes(library,item).length)send('serverShareTitle',{id:item.id})}}/>
  </div>
  const home=role==='off'&&!server.connecting&&!reviewing&&!finding&&!discover
  return <div className={home?'server share-menu local-start':'server'} ref={root}>
    {server.message&&(!discover||role!=='off'||server.connecting)&&<p role="alert">{server.message}</p>}
    {server.connecting&&!discover?<><LoadingStatus>{finding?'Connecting…':reviewing?'Preparing files…':'Checking selection…'}</LoadingStatus>
      <button className="server-secondary" data-primary onClick={leave}>Cancel</button></>:
    role==='guest'?<>
      <div className="server-bar"><span><Icon name="lock" size={16}/>Connected · {server.room}</span>
        <button aria-label="Disconnect" onClick={leave}>Disconnect</button></div>
      {!!server.deviceId&&<p className="server-identity">You’re Device {server.deviceId}</p>}
      <Catalog guest items={items}/>
    </>:role==='host'?<HostControls server={server} leave={leave}/>:
      reviewing?<>
      <h3>Review {items.length} {items.length===1?'file':'files'}</h3>
      <p>Guests can read the full files shown here.</p>
      <ReviewStrip items={items}/>
      {items.length>1&&<p className="review-hint">Select one to share it alone. Swipe up or use × to exclude.</p>}
      {folders.map(f=><div className="server-folder" key={f.id}><Icon name="folder" size={20}/>
        <strong dir="auto">{f.name} · {f.count}</strong>
        <button aria-label={'Remove '+f.name} onClick={()=>send('serverRemove',{id:f.id})}><Icon name="close" size={19}/></button></div>)}
      <div className="server-actions">
        <button className="server-secondary" data-primary disabled={items.length>=128} onClick={()=>send('serverPickFile')}>
          <Icon name="add" size={18}/>Add file</button>
        <button className="server-secondary" disabled={items.length>=128} onClick={()=>send('serverPick')}>
          <Icon name="folder" size={18}/>Add folder</button>
      </div>
      <button className="cta light" disabled={!items.length} onClick={()=>send('serverStart')}>Start sharing</button>
    </>:finding||discover?<>
      {discover?<NearbyShare server={server} back={back} close={close} cancel={leave}/>:<FindServer server={server} receive={receive} reset={reset} joining={()=>{joining.current=receive;if(receive)prepareChime()}}/>}
    </>:<>
      <p className="share-description">Share videos and music over the same Wi-Fi. Everyone controls their own playback.</p>
      <button data-primary className="server-entry" onClick={()=>choose(true)}><Icon name="episodes"/>
        <span><strong>Share a movie</strong><small>Choose one local title.</small></span><Icon name="right" size={18}/></button>
      <button className="server-entry" onClick={()=>send('serverPick')}><Icon name="folder"/>
        <span><strong>Share a folder</strong><small>Review files before sharing.</small></span><Icon name="right" size={18}/></button>
    </>}
  </div>
}

export function SharedFiles({current,close}:{current:number;close:()=>void}){
  const server=useHost('server')
  if(server?.role!=='guest')return <p>Disconnected</p>
  return <div className="server">
    <Catalog guest items={server.items||[]} current={current} close={close}/>
  </div>
}

function HostControls({server,leave}:{server:LocalServerState;leave:()=>void}){
  const {room,code,items=[],folders=[],members=0,devices=[],pending}=server
  const [showFiles,toggle]=useState(false)
  const [confirm,ask]=useState<{kind:'folder'|'device';id:number}>()
  const confirmRef=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    const el=confirmRef.current
    if(!el)return
    el.scrollIntoView({block:'nearest'})
    if(document.body.dataset.remote==='true')el.querySelector('button')?.focus({preventScroll:true})
  },[confirm])
  useEffect(()=>{
    if(confirm&&!(confirm.kind==='device'?devices.includes(confirm.id):folders.some(f=>f.id===confirm.id)))ask(undefined)
  },[devices,folders,confirm])
  const confirmAction=(kind:'device'|'folder',id:number)=>{
    if(confirm?.kind!==kind||confirm.id!==id)return null
    const device=kind==='device'
    const last=!device&&folders.length===1
    return <div className="server-confirm" ref={confirmRef}>
      <p>{device?'End this connection? A new code will be required.':
        last?'Removing the last folder stops sharing for everyone.':'Guests will lose access to this folder. Original files stay on this device.'}</p>
      <div>
        <button className="server-secondary" onClick={()=>ask(undefined)}>Cancel</button>
        <button className="cta light" onClick={()=>{
          if(last)leave()
          else send(device?'serverKick':'serverRemove',{id})
          ask(undefined)
        }}>{device?'Disconnect now':last?'Stop and remove':'Remove folder'}</button>
      </div>
    </div>
  }
  if(pending&&!server.adding)return <>
    <h3 dir="auto">Share {pending.folder.name}?</h3>
    <p>Guests will be able to read the selected files.</p>
    <ReviewStrip items={pending.items}/>
    <div className="server-actions">
      <button className="server-secondary" data-primary onClick={()=>send('serverDiscard',{id:pending.folder.id})}>Cancel</button>
      <button className="cta light" disabled={!pending.items.length} onClick={()=>send('serverAdd',{id:pending.folder.id})}>{pending.folder.name.startsWith('Selected file')?'Share file':'Share folder'}</button>
    </div>
    <button className="server-secondary" onClick={leave}>Stop sharing</button>
  </>
  return <>
    <div className="server-bar">
      <span><Icon name="lock" size={16}/>Open Player · {room}</span>
      <span>{members} {members===1?'guest':'guests'}</span>
    </div>
    {code?<div className="host-pin"><output>{code.slice(0,4)} {code.slice(4)}</output><p>One use · Expires in 5 minutes</p></div>:
      <p>Generate a code for each new device.</p>}
    <div className="server-actions">
      <button className="cta light" data-primary onClick={()=>send('serverRenew')}>New pairing code</button>
      {code&&<button className="server-secondary" onClick={()=>send('serverCancelCode')}>Cancel code</button>}
    </div>
    <h3>Connected devices</h3>
    {devices.map(id=><section key={id}>
      <div className="server-folder">
        <Icon name="network" size={18}/><strong>Device {id}</strong>
        <button className="server-manage" aria-label={'Disconnect Device '+id}
          onClick={()=>ask({kind:'device',id})}>Disconnect</button>
      </div>
      {confirmAction('device',id)}
    </section>)}
    {!members&&<p>On the other device, open Share and tap Find a server.</p>}
    <h3>Shared folders</h3>
    {folders.map(f=><section key={f.id}>
      <div className="server-folder">
        <Icon name="folder" size={19}/><strong dir="auto">{f.name}<small>{f.count} {f.count===1?'file':'files'}</small></strong>
        <button className="server-manage" disabled={server.adding} aria-label={'Remove '+f.name} onClick={()=>ask({kind:'folder',id:f.id})}>Remove</button>
      </div>
      {confirmAction('folder',f.id)}
    </section>)}
    <div className="server-actions">
      <button className="server-secondary" disabled={server.adding||items.length>=128} onClick={()=>{ask(undefined);send('serverPickFile')}}>Add file</button>
      <button className="server-secondary" disabled={server.adding||items.length>=128} onClick={()=>{ask(undefined);send('serverPick')}}>
        {server.adding?<LoadingRing/>:<Icon name="add" size={18}/>}{server.adding?'Checking folder…':'Add folder'}</button>
      <button className="server-secondary" aria-expanded={showFiles} onClick={()=>toggle(!showFiles)}>
        {showFiles?'Hide files':'Show files ('+items.length+')'}</button>
    </div>
    {showFiles&&<Catalog items={items} managing={!server.adding}/>}
    <button className="server-stop" onClick={leave}>Stop sharing</button>
  </>
}
