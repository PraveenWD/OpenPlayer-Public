import {LoadingRing,LoadingStatus} from './loading'
import {SettingOptions,SettingsSymbol,useSettingsScroll} from './settings-group'
import {useDeferredValue,useEffect,useLayoutEffect,useState,useRef,useMemo,useCallback,type ReactNode} from 'react'
import {createRoot} from 'react-dom/client'
import {createPortal} from 'react-dom'
import {code,play,send,useHost,preference,useCastNotices,useSurface,type Row,type Video,type Setting,type StreamKind} from './native'
import {Art,Deck,Detail,Hero,Poster,Rail,browseTabs,type Tab} from './library'
import {EmptyLibrary} from './empty-library'
import {resumePosterQueue,setPosterBrowsing} from './poster-queue'
import {grouped} from './genres'
import {useFeatured} from './featured'
import {indexTitles,searchTitles} from './library-search'
import {browseOrder,deckColumn,type BrowseKey,type DeckPosition} from './browse-order'
import {reduceMotion,useSelectionLine,useClickFeedback} from './motion'
import {useWheelScroll} from './navigation'
import {PanelView,Choice,Player} from './player'
import {HostGroup} from './group-chat'
import {Playlists} from './playlists'
import {StreamPrivacy} from './stream-privacy'
import {TorrentPicker} from './torrent'
import {LanguageDialog,MatchTitle} from './title'
import {LocalServer,SharePreview,shareEpisodes,useSharing} from './server'
import {PairForm} from './pair-form'
import {CastControls,CastFeedback,CastMenu,castMedia,StreamSharing} from './cast'
import {AppMark,Icon,Tool} from './icons'
import {arrows,autoFocusElement,useKey} from './navigation'
import {displayKey,keyChoices,resetShortcuts,useShortcutsState,writeShortcut,type ShortcutAction} from './shortcuts'
import './style.css'
import {AppearanceOptions,useAppearance} from './appearance'
import {Equalizer,equalizerSettings} from './equalizer'
import './episode-picker.css'
import './motion.css'
import './appearance.css'
import './settings.css'
import './surfaces.css'

type Modal='Share'|'Cast'|'Receive Cast'|'Find a server'|'Fix title match'|'Local Server'|'Playlists'|'Audio & Subtitles'|'Settings'|'Open-source licences'|'Browse'|'Add to library'|'More options'|'Watch Party'|'Remove from library'|'Clear library'
const pageSize=42
const getId=(list:Video[],r:Row)=>list[r.current].id
function Notice(){
  const notice=useHost('notice')
  return notice?<div className="notice" role="status">{notice}</div>:null
}
function RemovePrompt({item,close,remove}:{item?:Video;close:()=>void;remove:()=>void}){
  const safe=useRef<HTMLButtonElement>(null)
  useEffect(()=>{
    const previous=document.activeElement
    safe.current?.focus({preventScroll:true})
    return ()=>{if(previous instanceof HTMLElement&&previous.isConnected)previous.focus({preventScroll:true})}
  },[])
  return <div className="dimmer confirm" onClick={close}>
    <section className="prompt" role="dialog" aria-modal="true" aria-labelledby="remove-title"
        aria-describedby={item?'remove-item remove-note':'remove-note'} onClick={e=>e.stopPropagation()}>
      <h2 id="remove-title">{item?'Remove from library?':'Clear library?'}</h2>
      {item?<div className="remove-item">
        <div aria-hidden="true" className="remove-cover"><Icon name={item.audioOnly?'audio':'play'} size={18}/><Art item={item} eager/></div>
        <div>
          <strong id="remove-item" dir="auto">{item.title}{item.episode!=null&&<span> · {code(item)}</span>}</strong>
          <p id="remove-note">{item.stream?'This removes the saved stream from this device.':'The file stays on this device.'}</p>
        </div>
      </div>:<p className="clear-note" id="remove-note">
        This clears all titles, saved streams, playback progress and playlist entries from Open Player.
        Your files stay on this device. Automatic scanning at launch will turn off.
      </p>}
      <div className="prompt-actions">
        <button onClick={remove}>{item?'Remove':'Clear library'}</button>
        <button ref={safe} onClick={close}>Cancel</button>
      </div>
    </section>
  </div>
}
function Licences(){
  const [failed,fail]=useState(false)
  const entries=useHost('licences')
  const photos=useCastNotices()
  const [part,choose]=useState(0)
  const page=useRef<HTMLPreElement>(null)
  useEffect(()=>{
    if(entries)return
    const tag=document.createElement('script')
    tag.src='./licences.js'
    tag.onerror=()=>fail(true)
    document.head.appendChild(tag)
    return ()=>tag.remove()
  },[entries])
  useKey(e=>{
    if(!['PageDown','PageUp','ArrowDown','ArrowUp'].includes(e.key)||!page.current||page.current!==e.target)return false
    const el=page.current
    if(e.key==='ArrowUp'&&el.scrollTop<1)return false
    el.scrollBy({top:(e.key.endsWith('Down')?1:-1)*el.clientHeight*.74,behavior:'smooth'})
    return true
  })
  if(!entries)return failed?<p>Unable to open bundled notices.</p>:<LoadingStatus>Opening notices…</LoadingStatus>
  const pages=photos?entries.concat([['Cast images',photos]]):entries
  // Going offline while the image tab is open clears the online cache.
  const current=part<pages.length?part:0
  return <><div className="licence-nav">
    {pages.map(([name],i)=><button className="choice" aria-pressed={i===current} key={name}
      onClick={()=>{choose(i);page.current?.scrollTo(0,0)}}>{name}</button>)}
  </div><pre ref={page} className="licence-text" tabIndex={0}>{pages[current][1]}</pre></>
}

function RefreshLibrary({close}:{close?:()=>void}){
  const available=useHost('device')?.refreshLibrary
  const refreshing=useHost('refreshingLibrary')
  const scanning=useHost('scanningLibrary')
  if(!available)return null
  return <Choice name={refreshing?'Refreshing library…':'Refresh library'} disabled={refreshing||scanning} pending={refreshing}
    action={()=>{send('refreshLibrary');close?.()}}/>
}

const settingGuide:Record<string,string>={
  Home:'Genres, previews and title details',
  Stream:'HTTPS proxy, direct access and cache',
  Playback:'Resume, autoplay and sleep timer',
  Appearance:'Theme, text and animation speed',
  Audio:'Language, sound and equalizer',
  Video:'Picture size, quality and decoder',
  Controls:'Player buttons and shortcuts',
  'Auto pause':'Pause while these controls are open. Resume on close.',
  Subtitles:'Language, size and style',
  Files:'Choose what to scan',
}
function KeyboardSettings(){
  const keys=useShortcutsState()
  const device=useHost('device')!
  const skip=Number.parseInt(preference('skip'))||10
  const labels:Record<ShortcutAction,string>={playPause:'Play / pause',back10:'Back '+skip+' seconds',forward10:'Forward '+skip+' seconds',fullscreen:'Full screen',mute:'Mute'}
  return <section className="keyboard-settings" aria-label="Keyboard shortcuts">
    <p>Select a key to change it.</p>
    {(Object.keys(labels) as ShortcutAction[]).filter(action=>action!=='fullscreen'||device.fullscreen).map(action=><div className="shortcut-row" key={action}>
      <span>{labels[action]}</span><button type="button" aria-label={labels[action]+' key'} onClick={()=>{
        const list=keyChoices[action].filter(key=>!device.tv||key!=='Enter'),i=list.indexOf(keys[action]);writeShortcut(action,list[(i+1)%list.length])
      }}>{displayKey(keys[action])}</button>
    </div>)}
    <button className="choice shortcut-reset" type="button" onClick={resetShortcuts}>Reset keyboard shortcuts</button>
  </section>
}
function Settings({privacy,section,expand,select,pick,filter,search,licences,confirmClear}:{privacy:React.ReactNode;section?:string;expand:(name:string)=>void;licences:()=>void;confirmClear:()=>void;select?:Setting;pick:(s?:Setting)=>void;filter:string;search:(value:string)=>void}){
  const all=useHost('settings')
  const refreshing=useHost('refreshingLibrary')
  const scanning=useHost('scanningLibrary')
  const followGroup=useSettingsScroll()
  // Settings are local. Keep the visible rows and the typed filter in the
  // same render so Enter or a quick tap cannot activate the previous result.
  const needle=filter.trim().toLocaleLowerCase()
  const eq=equalizerSettings(all)
  const groups=all.map(g=>({...g,settings:g.settings.filter(s=>{
    if(s.key==='layout')return false
    if(!needle&&s.key.startsWith('light')&&!g.settings.some(o=>o.key==='advancedBrightness'&&o.index===1))return false
    // The Audio row opens the full editor. Search can still reach the
    // original per-band selectors by frequency, preamp or gain.
    if(g===eq?.group&&g.name.toLocaleLowerCase().includes(needle))return false
    const extra=s===eq?.preset?'EQ '+eq.group.name:g===eq?.group?s.label.replaceAll(' ',''):''
    return [g.name,s.label,s.hint||'',extra,...s.values].join(' ').toLocaleLowerCase().includes(needle)
  })})).filter(g=>g.settings.length)
  const device=useHost('device')!
  const showPrivacy=device.torrent&&'stream https proxy only direct access privacy torrent'.includes(needle)
  if(showPrivacy&&!groups.some(g=>g.name==='Stream'))groups.push({name:'Stream',settings:[]})
  const shown=section??groups[0]?.name
  const refresh=device.refreshLibrary&&'refresh library remove missing deleted videos'.includes(needle)
  const clear=device.clearArtwork&&'clear thumbnail cache storage'.includes(needle)
  const clearLibrary=device.clearLibrary&&(!needle||'clear library remove all titles empty library files stay on device'.includes(needle))
  const legal='about open source notices licences licenses'.includes(needle)
  // Keyboard shortcut editing is a Windows feature. Android touch and TV
  // remotes use the native focus/navigation layer and should never expose
  // keyboard-only controls in Settings or search results.
  const keyboard=device.platform==='windows'&&!!needle&&'keyboard shortcuts keys hotkeys'.includes(needle)
  if(select?.key==='eq'&&eq)return <Equalizer controls={eq} close={()=>pick()}/>
  if(select?.key==='theme'||select?.key==='accent')return <AppearanceOptions setting={select} close={()=>pick()}/>
  if(select)return <><div className="settings-list settings-values">{select.values.map((name,index)=>({name,index}))
    .sort((a,b)=>select.key==='rate'?parseFloat(a.name)-parseFloat(b.name):a.index-b.index)
    .map(({name,index})=>
    <Choice key={name} name={name} on={index===select.index}
      action={()=>{send('setting',{key:select.key,index});pick()}}/>)}</div>{select.hint&&<p>{select.hint}</p>}</>
  return <>
  <label className="setting-search">
    <Icon name="search" size={18}/>
    <input className="query" type="search" placeholder="Search settings" aria-label="Search settings"
      autoComplete="off" maxLength={90} value={filter} onChange={event=>{
        const list=event.currentTarget.closest<HTMLElement>('.panel-content')
        if(list)list.scrollTop=0
        search(event.currentTarget.value)
      }}/>
  </label>

  {needle&&!groups.length&&!clear&&!clearLibrary&&!refresh&&!legal&&!keyboard&&<p>No settings found</p>}
  {groups.map(g=><section className="setting-section" key={g.name}>
    {needle?<h3><SettingsSymbol name={g.name}/>{g.name}</h3>:
      <button type="button" className="settings-group" aria-expanded={shown===g.name}
        aria-label={g.name} data-primary={shown===g.name||undefined}
        onClick={event=>{
          followGroup(event.currentTarget,shown!==g.name)
          expand(shown===g.name?'':g.name)
        }}>
        <SettingsSymbol name={g.name}/>
        <span className="setting-copy">{g.name}{settingGuide[g.name]&&<small>{g.name==='Controls'&&device.platform!=='windows'?'Player buttons and gestures':settingGuide[g.name]}</small>}</span>
        <Icon name="down" size={17}/>
      </button>}
    <SettingOptions open={!!needle||shown===g.name} filtering={!!needle}>
    <div className="settings-list">{showPrivacy&&g.name==='Stream'&&privacy}{g.settings.map(option=>{
      const value=option.values[option.index]
      const bool=option.values.length===2 && option.values.includes('On')&&option.values.includes('Off')
      return <div key={option.key} className="setting-item">
        <button data-setting={option.key} role={bool?'switch':undefined} aria-checked={bool?value==='On':undefined} onClick={()=>{if(bool) send('setting',{key:option.key,index:1-option.index});else {expand(g.name);pick(option)}}} className="setting-row">
          <span>{option.label}</span>
          {bool?<span className={'toggle '+(value==='On'?'on':'')} aria-label={value}><i/></span>:
            <span>{option.key==='accent'&&<i className="accent-chip"/>}{value}<Icon name="right" size={16}/></span>}
        </button>
        {bool&&option.hint&&<p>{option.hint}</p>}
      </div>
    })}</div>
    {!needle&&device.platform==='windows'&&g.name==='Controls'&&<><h3>Keyboard shortcuts</h3><KeyboardSettings/></>}
    </SettingOptions>
  </section>)}
  {keyboard&&<><h3>Keyboard shortcuts</h3><KeyboardSettings/></>}
  {!needle&&(device.scan||refresh||clear||clearLibrary)&&<h3>Manage files</h3>}
  <div className="settings-list settings-actions">
    {device.scan&&!needle&&<Choice name="Find movies & series" disabled={scanning||refreshing} pending={scanning} action={()=>send('scan')}/>}
    {refresh&&<RefreshLibrary/>}
    {clear&&<Choice name="Clear thumbnail cache" action={()=>send('clearArtwork')}/>}
    {clearLibrary&&<Choice name="Clear library" destructive disabled={refreshing||scanning} action={confirmClear}/>}
    {legal&&<Choice name="Open-source licences" action={licences}/>}
  </div>
  <div className="about"><b>Open Player</b>
    <p>Your library and playback progress stay on this device.</p>
    {(device.platform==='android'||device.platform==='windows')&&<p>{device.platform==='android'?'AndroidX Media3':'libmpv'} · Includes FFmpeg libraries under LGPL 2.1 or later. See the bundled notices for source and licence details.</p>}
  </div>
  </>
}
function Party({item,stream,footer}:{item?:Video;stream:(item:Video)=>void;footer?:HTMLElement|null}) {
  const status=useHost('party')
  const nearby=useHost('nearby')
  const [selected,select]=useState('')
  const rooms=nearby?.rooms||[]
  const searching=!nearby||nearby.scanning
  const room=rooms.includes(selected)?selected:rooms.length===1?rooms[0]:''
  function discover(){
    select('')
    send('discover')
  }
  useEffect(()=>{send('discover')},[])
  if(status?.connecting){
    const cancel=<Choice name="Cancel" action={()=>send('leave')}/>
    return <><LoadingStatus>Connecting on your local network…</LoadingStatus>{footer?createPortal(cancel,footer):cancel}</>
  }
  return <div className="room-options">
    {item?.stream?<StreamSharing item={item} party start={()=>stream(item)}/>:
      item&&<HostGroup item={item} actionSlot={footer} start={chat=>send('host',{id:item.id,chat})}/>}
    <div className="nearby-header">
      <h3>Join a session</h3>
      <button disabled={searching} onClick={discover}>Refresh</button>
    </div>
    <div role="status" aria-live="polite">
      {searching?<LoadingStatus>Looking for hosts on this Wi-Fi…</LoadingStatus>:nearby?.unavailable?
        <p>Connect to a local network, then refresh.</p>:!rooms.length?
        <p>No hosts found. Open a video on another device, choose Watch Party and select Host this video. Use the same Wi-Fi on both devices.</p>:null}
    </div>
    {!searching&&rooms.map(id=><Choice key={id} name={'Open Player · '+id} on={id===room} action={()=>select(id)}/>)}
    {!searching&&!!rooms.length&&<>
      {room?<PairForm key={room} room={room} party disabled={!!searching} connect={code=>send('join',{room,code})}/>:
        <p>Choose the room shown on the host.</p>}
    </>}
    {status?.message&&<p role="alert">{status.message}</p>}
  </div>
}
function MovieShareParty({item,stream}:{item:Video;stream:(item:Video)=>void}){
  const [footer,setFooter]=useState<HTMLDivElement|null>(null)
  return <div className="movie-share-child-frame">
    {/* Let the opener's real CSS size this child. Do not load duplicate
        artwork or include any interactive controls in the sizing frame. */}
    <div className="title-pop title-share-preview share-menu movie-share-outline" aria-hidden="true" inert>
      <div className="title-picture share-context-art share-preview"/>
      <strong dir="auto" className="share-preview-title">{item.title}</strong>
      <div className="title-options">
        <span className="share-context" data-share-layout-action><Icon name="forwardShare" size={19}/>Share movie</span>
        <span data-share-layout-action><Icon name="people" size={19}/>Watch Party</span>
      </div>
    </div>
    <div className="movie-share-child">
      <div className="movie-party-scroll"><Party item={item} stream={stream} footer={footer}/></div>
      <div className="movie-party-footer" ref={setFooter}/>
    </div>
  </div>
}

function App(){
  useClickFeedback()
  useAppearance()
  const device=useHost('device')
  const library=useHost('library')
  const groups=useHost('settings')
  const video=useSurface()
  const streams=useHost('streams')
  const [trackKind,setKind]=useState<StreamKind>()
  const [allowPreview,enablePreview]=useState(false)
  // Selecting a language may resume a sample seen on this title. It must
  // never start playback or introduce a preview that hadn't started yet.
  const previewed=useRef(false)
  const party=useHost('party')
  const {server,busy,canServe}=useSharing()
  const {items,rows}=library
  const genreIndex=useHost('genreIndex')
  const groupByGenre=preference('genreRows')!=='Off'
  const [tab,change]=useState<Tab>('Home')
  const returningFromFinder=useRef(false)
  const [selection,pick]=useState<number|null>(null)
  const order=useRef<BrowseKey[]>([])
  const {ordered,keys,nativeKeys}=useMemo(()=>browseOrder(library,order.current),[library])
  useLayoutEffect(()=>{order.current=keys},[keys])
  const [hover,focus]=useState(0)
  const [at,move]=useState<DeckPosition|null>(null)
  const [modal,dialog]=useState<Modal>()
  const [moviePartySource,setMoviePartySource]=useState<number>()
  useEffect(()=>{if(modal!=='Watch Party')setMoviePartySource(undefined)},[modal])
  const [shareTarget,reviewTitle]=useState<Video>()
  const [afterStream,prepareSharing]=useState<{id:number;menu:'Cast'|'Watch Party'}>()
  const review=useRef<{id:number;restart:boolean}|undefined>(undefined)
  useEffect(()=>{
    const request=(event:Event)=>{
      const {id,restart}=(event as CustomEvent<{id:number;restart:boolean}>).detail
      if(!Number.isSafeInteger(id)||id<=0)return
      if(video&&!video.sample){
        review.current={id,restart}
        send('stop')
      }else{
        change('Stream');pick(null);move(null);dialog(undefined);options(undefined)
        send('reviewStream',{id,...(restart?{restart:true}:{})})
      }
    }
    if(!video&&review.current){
      change('Stream');pick(null);move(null);dialog(undefined);options(undefined)
      const {id,restart}=review.current
      send('reviewStream',{id,...(restart?{restart:true}:{})})
      review.current=undefined
    }
    window.addEventListener('request-stream',request)
    return ()=>window.removeEventListener('request-stream',request)
  },[video?.id,video?.sample])
  // Preserve tile identity during rapid movement. Only the shell needs the
  // current hover id and each click should see the latest collection.
  const onPoster=useRef(open)
  useLayoutEffect(()=>{onPoster.current=open})
  const openPoster=useCallback((row:Row,railName?:string)=>onPoster.current(row,railName),[])
  const focusPoster=useCallback((v?:Video)=>focus(v?.id||0),[])
  const [setting,options]=useState<Setting>()
  const proxy=useHost('streamProxy')
  const [changingProxy,changeProxy]=useState(false)
  useEffect(()=>changeProxy(false),[proxy])
  const [settingFilter,filterSettings]=useState('')
  const [settingGroup,openGroup]=useState<string>()
  const previousOption=useRef<string|undefined>(undefined)
  useEffect(()=>{
    if(modal==='Clear library')return
    if(modal!=='Settings'){
      filterSettings('')
      openGroup(undefined)
      previousOption.current=undefined
      return
    }
    if(setting)previousOption.current=setting.key
    else if(previousOption.current){
      const previous=document.querySelector<HTMLElement>('[data-setting="'+previousOption.current+'"]')
      previous?.scrollIntoView({block:'center'})
      if(device?.tv)previous?.focus()
    }
  },[modal,setting])
  const [query,search]=useState('')
  // Only defer full-library searches that exceed the first page of results.
  const resultsQuery=useDeferredValue(items.length>pageSize?query:null)??query
  const scanning=useHost('scanningLibrary')
  const refreshing=useHost('refreshingLibrary')
  const libraryPending=!!(scanning||refreshing)
  const [limit,setLimit]=useState(pageSize)
  const scroller=useRef<HTMLDivElement>(null)
  const navTabs=useSelectionLine(tab)
  const view=useRef<HTMLDivElement>(null)
  const last=useRef(0), wheel=useRef(0), savedScroll=useRef(0)
  const offsets=useRef(new Map<string,number>())
  const originRail=useRef<string|undefined>(undefined)
  const deckColumns=useRef(new Map<string,DeckPosition>())
  const displayed=useRef(false)
  const beforePlay=useRef<{sheet:HTMLElement;top:number;rail?:HTMLElement|null;left:number}|null>(null)
  const lastFocus=useRef<HTMLElement|null>(null)
  // A stream can publish its first frame before the updated catalogue arrives.
  // Keep the same player mounted across that handoff, including an empty device.
  const local=video&&!video.sample&&!video.sharedTitle?items.find(v=>v.id===video.id):undefined
  const active:Video|undefined=local||(video&&!video.sample&&(video.sharedTitle||video.torrent)?
    {id:video.id,title:video.sharedTitle||'Stream',audioOnly:video.audioOnly,duration:video.duration,position:0,
      stream:!!video.torrent&&!video.sharedTitle,season:null,episode:null,finished:false}:undefined)
  const details=selection!=null?rows.find(r=>r.entries.some(i=>items[i].id===selection)):undefined
  // Live artwork can arrive under a mouse pointer or TV selection. Keep
  // that shelf stable until the user leaves it, even on the first match.
  const restingIndex=useRef(genreIndex)
  const keepOrder=!!(hover||at)&&!!genreIndex&&groupByGenre
  useLayoutEffect(()=>{if(!keepOrder)restingIndex.current=genreIndex},[keepOrder,genreIndex])
  const visibleIndex=keepOrder?restingIndex.current:genreIndex
  const genres=useMemo(()=>grouped(ordered,items,visibleIndex,groupByGenre),[ordered,items,visibleIndex,groupByGenre])
  const shelves=useMemo(()=>{
    if(!groupByGenre||!genres.some(g=>g.title!=='Local'))return library.shelves
    const indices=new Map(rows.map((r,i)=>[r,i]))
    return [...library.shelves.filter(s=>s.title==='Continue Watching'||s.title==='Stream'),
      ...genres.map(g=>({title:g.title,rows:g.rows.map(r=>indices.get(r)!)})),
      ...library.shelves.filter(s=>s.title!=='Continue Watching'&&s.title!=='Stream')]
  },[genres,rows,library.shelves,groupByGenre])
  const validAt=useMemo<[number,number]|null>(()=>{
    if(!at)return null
    const y=shelves.findIndex(s=>s.title===at.shelf)
    if(y<0||!shelves[y].rows.length)return null
    return [y,deckColumn(shelves[y].rows,nativeKeys,at)]
  },[at,shelves,nativeKeys])
  const feature=useFeatured(ordered,keys,items,tab==='Home'&&!validAt&&!details&&!active&&!modal)
  const browsing=validAt?rows[shelves[validAt[0]].rows[validAt[1]]]:feature.row
  const current=details||browsing
  const item=current?items[current.current]:undefined
  const choosing=modal==='Audio & Subtitles'
  const factsId=active||(modal&&!choosing)?undefined:details||validAt?item?.id:feature.nextId||hover||(tab==='Home'?item?.id:undefined)
  const sampling=!!(!modal&&video?.sample&&video.state==='playing'&&
    (details?details.entries.some(i=>items[i].id===video.id):tab==='Home'&&!validAt&&video.id===item?.id))
  useEffect(()=>{
    if(details&&sampling)previewed.current=true
    document.body.classList.toggle('previewing',sampling)
    return ()=>document.body.classList.remove('previewing')
  },[sampling,!!details])
  useEffect(()=>{
    if(!details)enablePreview(false)
    if(choosing&&!details)dialog(undefined)
  },[!!details,choosing])
  const online=preference('online')==='On'
  const wasRefreshing=useRef(false)
  useEffect(()=>{
    if(wasRefreshing.current&&!refreshing)resumePosterQueue()
    wasRefreshing.current=!!refreshing
  },[refreshing])
  const browsingPosters=!!device&&online&&!active&&!details&&!validAt&&!modal
  useLayoutEffect(()=>{
    setPosterBrowsing(browsingPosters,!!active)
    return ()=>setPosterBrowsing(false,false)
  },[browsingPosters,!!active,online])
  const [small,isSmall]=useState(matchMedia('(orientation:portrait)').matches)
  const tv=!!device?.tv
  const phone=!!device&&!tv&&(device.platform==='android'||device.platform==='ios')
  const streamPage=tab==='Stream'&&!!device?.torrent
  const mobileSettings=phone&&!details&&modal==='Settings'
  const light=!!device?.compactMotion||navigator.hardwareConcurrency<=4
  // Rebuild an expired Windows output while the user approaches Play.
  // This hint has no title ID, never opens media and is ignored during playback.
  const prepare=device?.platform==='windows'&&!!items.length&&!video&&!modal&&preference('low')!=='On'
  useEffect(()=>{
    if(!prepare)return
    let next=0
    const ready=(event:Event)=>{
      const now=performance.now()
      if(now<next||document.hidden||!(event.target instanceof Element))return
      if(!event.target.closest('[data-start],[data-detail-play],[data-episode],.round-play'))return
      next=now+5000
      send('prepareOutput')
    }
    document.addEventListener('pointerover',ready)
    document.addEventListener('focusin',ready)
    return ()=>{
      document.removeEventListener('pointerover',ready)
      document.removeEventListener('focusin',ready)
    }
  },[prepare])
  useWheelScroll(scroller,device?.platform==='windows'&&!active&&!details&&!validAt&&!modal)
  const category=(name:string)=>shelves.find(v=>v.title===name)?.rows.map(i=>rows[i])||[]
  const searchIndex=useMemo(()=>tab==='Search'?indexTitles(library):null,[tab,library])
  const tabTitle=tab.startsWith('Genre:')?tab.slice(6):tab
  const [genreFilter,setGenreFilter]=useState('')
  const tabRows=useMemo(()=>{
    if(tab==='Recently Added'||tab==='Stream')return category(tab)
    if(tab==='Shows')return ordered.filter(row=>items[row.current].episode!=null)
    if(tab==='Movies')return ordered.filter(row=>items[row.current].episode==null&&!items[row.current].audioOnly)
    if(tab==='Audio')return ordered.filter(row=>items[row.current].audioOnly)
    if(resultsQuery.trim()&&searchIndex)return searchTitles(searchIndex,resultsQuery)
    if(tab.startsWith('Genre:'))return genres.find(g=>g.title===tabTitle)?.rows||[]
    return rows
  },[tab,tabTitle,resultsQuery,library,searchIndex,ordered,genres,shelves,items])
  // Use exactly the Home classification. A show belongs to one genre,
  // including when its resume episode changes or matches arrive late.
  const categories=useMemo(()=>{
    if(!groupByGenre||tab!=='Movies'&&tab!=='Shows')return []
    const included=new Set(tabRows)
    return genres.map(g=>({title:g.title,rows:g.rows.filter(r=>included.has(r))})).filter(g=>g.rows.length)
  },[genres,groupByGenre,tab,tabRows])
  const selectedGenre=categories.find(g=>g.title===genreFilter)
  const filtered=selectedGenre?.rows??tabRows
  function chooseGenre(name:string){
    setGenreFilter(name);setLimit(pageSize);focus(0)
    savedScroll.current=0;last.current=0
    if(scroller.current)scroller.current.scrollTop=0
  }
  useEffect(()=>{
    send('ready')
    const orient=matchMedia('(orientation:portrait)')
    const change=()=>isSmall(orient.matches)
    orient.addListener(change)
    return ()=>orient.removeListener(change)
  },[])
  useEffect(()=>{
    if(!device)return
    document.body.classList.toggle('tv',tv)
    if(tv)document.body.dataset.remote='true'
    document.body.dataset.device=device.platform
    document.body.dataset.low=String(preference('low')==='On')
    document.body.dataset.light=String(light)
  },[device,tv,groups,light])
  // Preserve just the page that was on screen. Its object URLs, decoded
  // artwork and episode rail stay attached. Direct file opens have no
  // page to retain and never start a hidden library behind the player.
  const keepServerPanel=modal==='Local Server'||modal==='Find a server'
  const showPage=!active||keepServerPanel||displayed.current
  useLayoutEffect(()=>{
    document.body.classList.toggle('playing',!!active)
    if(active) {
      prepareSharing(undefined)
      const sheet=view.current?.querySelector<HTMLElement>('.detail,.feed')
      if(sheet&&!beforePlay.current){
        const rail=sheet.querySelector<HTMLElement>('.episode-list')
        beforePlay.current={sheet,top:sheet.scrollTop,rail,left:rail?.scrollLeft||0}
      }
      if(!keepServerPanel)dialog(undefined)
      options(undefined);focus(0)
      return
    }
    displayed.current=!!device&&!!view.current
    const previous=beforePlay.current
    beforePlay.current=null
    if(previous&&previous.sheet.isConnected){
      previous.sheet.scrollTop=previous.top
      if(previous.rail)previous.rail.scrollTo({left:previous.left,behavior:'instant'})
      if(document.body.dataset.remote==='true'){
        const last=lastFocus.current
        if(last?.isConnected)last.focus({preventScroll:true})
        else autoFocusElement('[data-detail-play],[data-start]',true)
      }
      return
    }
    if(!details&&scroller.current){
      scroller.current.scrollTop=savedScroll.current
      for(const rail of scroller.current.querySelectorAll<HTMLElement>('[data-rail]')){
        const x=offsets.current.get(rail.dataset.rail!)
        const strip=rail.querySelector<HTMLElement>('.scroller')
        if(strip&&x)strip.scrollTo({left:x,behavior:'instant'})
      }
    }
    if(!details&&validAt)autoFocusElement('[data-deck]',true)
    if(!details&&!validAt){
      const rail=originRail.current
      const scope=rail?'[data-rail="'+rail+'"]':'.grid'
      const poster=scope+' [data-poster="'+last.current+'"] .poster-face'
      if(last.current&&scroller.current?.querySelector(poster))autoFocusElement(poster)
      else if(streamPage){
        const recent='.stream-history [data-stream-id="'+last.current+'"] .stream-entry'
        autoFocusElement(last.current&&scroller.current?.querySelector(recent)?recent:'.stream-source [data-primary],#stream-link')
      }
      else if(tab==='Search')autoFocusElement('.query',true)
      else autoFocusElement('[data-start],.grid .poster-face,.feed .rail .poster-face')
    }
  },[!!device,!!active,!!details,tab,!!validAt,!!item])
  useEffect(()=>{
    if(!device||active)return
    const request=()=>send('facts',{id:online&&factsId&&!items.find(v=>v.id===factsId)?.audioOnly?factsId:0,cast:!!details})
    const timer=hover&&online&&!details?window.setTimeout(request,260):0
    if(!timer)request()
    if(online&&factsId)window.addEventListener('online',request)
    return ()=>{
      window.clearTimeout(timer)
      window.removeEventListener('online',request)
    }
  },[factsId,online,device,hover,!!details,!!active,items])
  useEffect(()=>{
    if(!active&&details)last.current=items[details.current].id
  },[details,active])
  function go(next:Tab){
    if(streamPage&&next!=='Stream')send('torrentClear')
    prepareSharing(undefined)
    reviewTitle(undefined)
    if(next==='Search'&&tab==='Search'&&!details&&!modal){
      const input=scroller.current?.querySelector<HTMLInputElement>('.query')
      input?.focus();input?.select()
      return
    }
    change(next);pick(null);move(null);focus(0);dialog(undefined);options(undefined)
    search('');setGenreFilter('');setLimit(pageSize);last.current=0;savedScroll.current=0
    deckColumns.current.clear()
    if (scroller.current)scroller.current.scrollTop=0
    view.current?.classList.remove('scrolled')
    offsets.current.clear()
    if(next==='Home')feature.reset()
  }
  function open(row:Row,railName?:string){
    // Switching titles from the details sheet keeps the original Home
    // position and focus target for Back, even if a shelf is hidden.
    if(details){
      previewed.current=false
      pick(getId(items,row));enablePreview(true);focus(0)
      return
    }
    originRail.current=railName
    savedScroll.current=scroller.current?.scrollTop||0
    offsets.current.clear()
    scroller.current?.querySelectorAll<HTMLElement>('[data-rail]').forEach(rail=>{
      const x=rail.querySelector<HTMLElement>('.scroller')?.scrollLeft
      if(x)offsets.current.set(rail.dataset.rail!,x)
    })
    previewed.current=false
    pick(getId(items,row));enablePreview(true);focus(0);last.current=getId(items,row)
  }
  function close(){
    prepareSharing(undefined)
    reviewTitle(undefined)
    if((modal==='Watch Party'||modal==='Find a server')&&party?.connecting)send('leave')
    // Cancelling discovery releases only a pending request. A successful
    // Receive Cast also dismisses the panel and must keep its media ticket.
    if((modal==='Receive Cast'||modal==='Find a server'||modal==='Local Server'||modal==='Cast')&&server?.role==='off')send('serverClear')
    if(setting)options(undefined)
    else if(modal==='Open-source licences'||modal==='Clear library') dialog('Settings')
    else if(modal)dialog(undefined)
    else if(details){
      const expanded=view.current?.querySelector<HTMLButtonElement>('.recommend-toggle[aria-expanded=true]')
      if(expanded){expanded.focus({preventScroll:true});expanded.click()}
      else pick(null)
    }
    else if(validAt)move(null)
    else if(streamPage&&scroller.current?.querySelector('[data-stream-cancel]')){
      scroller.current.querySelector<HTMLButtonElement>('[data-stream-cancel]')?.click()
    }
    else if(tab!=='Home')go('Home')
    else if(scroller.current&&scroller.current.scrollTop>10)scroller.current.scrollTo({top:0,behavior:reduceMotion()?'auto':'smooth'})
    else send('exit')
  }
  function browse(dy:number,dx?:number){
    if(!shelves.length)return
    const column=(y:number)=>deckColumn(shelves[y].rows,nativeKeys,deckColumns.current.get(shelves[y].title))
    const position=(y:number,x:number)=>({shelf:shelves[y].title,key:nativeKeys[shelves[y].rows[x]],column:x})
    if(!validAt) {if(dy>0){focus(0);move(position(0,column(0)))}return}
    const [r,c]=validAt
    deckColumns.current.set(shelves[r].title,position(r,c))
    if(r===0&&dy<0){move(null);return}
    const y=Math.max(0,Math.min(shelves.length-1,r+dy))
    const requested=y!==r?(dx??column(y)):c+(dx??0)
    const x=Math.max(0,Math.min(shelves[y].rows.length-1,requested))
    if(y!==r||x!==c)move(position(y,x))
  }
  function scrollDeck(e:React.WheelEvent){
    if((!tv&&!validAt)||small||tab!=='Home'||modal||details||Math.abs(e.deltaY)<=Math.abs(e.deltaX)||!shelves.length)return
    const now=performance.now()
    if(wheel.current&&now-wheel.current<390)return
    wheel.current=now
    browse(Math.sign(e.deltaY))
  }
  useKey(e=>{
    if(active)return false
    if(e.key==='Escape'||e.key==='BrowserBack'){
      const castBack=tv&&modal==='Cast'&&document.querySelector<HTMLButtonElement>('[data-cast-nested=true] .cast-panel-back')
      const localShareBack=tv&&modal==='Local Server'&&document.querySelector<HTMLButtonElement>('[data-local-share-screen] .local-share-panel-back')
      const homeFinderBack=modal==='Find a server'&&tab==='Home'&&!details&&
        document.querySelector<HTMLButtonElement>('.panel[aria-label="Find a server"] [data-finder-back]')
      if(castBack)castBack.click()
      else if(localShareBack)localShareBack.click()
      else if(homeFinderBack)homeFinderBack.click()
      else close()
      return true
    }
    if(modal==='Open-source licences'&&e.target instanceof HTMLPreElement&&(e.key==='ArrowDown'||e.key==='ArrowUp'&&e.target.scrollTop>0))return false
    if(modal||streamPage&&!details)return arrows(e)
    if(e.ctrlKey&&e.key.toLowerCase()==='p'&&(!party||party.role==='off')){dialog('Playlists');return true}
    if(e.ctrlKey&&['o','l','f'].includes(e.key.toLowerCase())){
      if(e.key.toLowerCase()==='f')go('Search')
      else send(e.key.toLowerCase()==='l'?'folder':'open')
      return true
    }
    if(e.target instanceof HTMLInputElement) {
      if(e.isComposing)return false
      if(e.key==='Enter'||e.key==='ArrowDown'){
        document.body.dataset.remote='true'
        autoFocusElement('.grid .poster-face',true);return true
      }
      if(e.key!=='ArrowDown'&&e.key!=='ArrowUp')return false
    }
    if(e.key==='F5'&&device?.refreshLibrary&&!details&&!modal){
      if(!e.repeat&&!libraryPending)send('refreshLibrary')
      return true
    }
    if(e.key===','){dialog('Settings');return true}
    if(!details && !small && tab==='Home'){
      if(validAt && e.key.startsWith('Arrow')){
        const map:Record<string,[number,number?]>={ArrowDown:[1],ArrowUp:[-1],ArrowLeft:[0,-1],ArrowRight:[0,1]}
        browse(...map[e.key]);return true
      }
      if(e.key==='ArrowDown' && item && !(document.activeElement?.closest('.navbar,.rail'))){
        document.body.dataset.remote='true'
        browse(1);return true
      }
    }
    if(e.key==='F11'&&device?.fullscreen){send('fullscreen');return true}
    return arrows(e)
  })
  const classic=small && preference('home')!=='Full bleed'
  const watching=category('Continue Watching')
  const phoneSection=classic&&tab!=='Home'
  const destinations:Tab[]=['Home','Search']
  // Exclude titles already in Continue Watching when opening mobile Home.
  // Keep that selection until leaving Home so Back restores the same rail
  // even when an asynchronous progress update arrives after the video.
  const initialWatching=useRef<Set<BrowseKey>|null>(null)
  const exclusions=useMemo(()=>{
    if(!classic||tab!=='Home'||!nativeKeys.length)return null
    return initialWatching.current||new Set((shelves.find(v=>v.title==='Continue Watching')?.rows||[]).map(i=>nativeKeys[i]))
  },[classic,tab,nativeKeys,shelves])
  useLayoutEffect(()=>{initialWatching.current=exclusions},[exclusions])
  const homeRows=useMemo(()=>{
    const hidden=new Set(exclusions?.size?ordered.filter((_,i)=>exclusions.has(keys[i])):[])
    // Keep matched genres and the independent stream history stable as the banner rotates.
    // A stream can have a genre but it is never a local file.
    const rails=genres.map(g=>({...g,rows:g.rows.filter(r=>
      items[r.current].stream||r!==ordered[0]&&!hidden.has(r)
    )})).filter(g=>g.rows.length)
    // In a one-title library the hero is also the only available poster.
    return !rails.length&&!hidden.size&&ordered.length===1?genres:rails
  },[exclusions,genres,ordered,keys,items])
  if(!device)return <div className="loading" role="status" aria-label="Opening library"><LoadingRing/></div>
  const stream=()=>go('Stream')
  const streamLink=device.torrent&&<Choice name="Stream" action={stream}/>
  const add=()=>dialog('Add to library')
  const settings=()=>{options(undefined);dialog('Settings')}
  const windowsToolbar=device.platform==='windows'&&!tv
  const keepCast=windowsToolbar&&!!server
  const canCast=canServe&&(!busy||!!castMedia(server)||server?.role==='guest'||server?.role==='off'&&!server.folders?.length)
    &&(!windowsToolbar||!server?.connecting&&!server?.scanning)
  const castUnavailable=!canServe?'End Watch Party before casting.':server?.connecting||server?.scanning?
    'Wait for the current connection or scan before casting.':'Disconnect Local Share before casting.'
  const castAction=()=>dialog('Cast')
  const showSharing=()=>{returningFromFinder.current=false;dialog('Share')}
  const castTitle=canServe&&server&&item&&(!busy||server.role==='host'&&castMedia(server))
    ?()=>dialog('Cast'):undefined
  function startForSharing(title:Video,menu:'Cast'|'Watch Party'){
    if(!title.stream||busy||!canServe)return
    // Go through the normal review and proxy consent flow. Playback opens
    // the chosen controls, never a room, and only for this catalog item.
    prepareSharing({id:title.id,menu})
    play(title)
  }
  function featureBy(delta:number){
    feature.choose(delta)
    focus(0)
  }
  const lists=(!party||party.role==='off'&&!party.connecting)&&items.length>0&&
    <Choice name="Playlists" action={()=>dialog('Playlists')}/>
  function source() {
    const run=(action:string)=>{dialog(undefined);send(action)}
    return <>
      {device?.pick&&<Choice name="Open video or audio" action={()=>run('open')}/>}
      {device?.folder&&<Choice name="Add folder" action={()=>run('folder')}/>}
      {device?.scan&&<Choice name="Find movies & series" disabled={libraryPending} pending={scanning} action={()=>run('scan')}/>}
      <RefreshLibrary close={()=>dialog(undefined)}/>
      {lists}
    </>
  }
  const movieCastDetails=!!(details&&item&&!item.stream&&!item.audioOnly&&item.episode==null)
  const movieShareChild=modal==='Watch Party'&&!phone&&movieCastDetails&&moviePartySource===item?.id
  function sheet(name:Modal):ReactNode {
    if(name==='Share'&&server&&details&&item){
      const series=shareEpisodes(library,item)
      return <div className="title-pop title-share-preview share-menu">
        <SharePreview item={item} episodes={series.length}/>
        <div className="title-options">
          <button className="share-context" data-primary disabled={!canServe} onClick={()=>{
            if(busy){reviewTitle(undefined);dialog('Local Server');return}
            if(item.stream){dialog('Cast');return}
            reviewTitle(item);dialog('Local Server')
            if(!series.length)send('serverShareTitle',{id:item.id})
          }}><Icon name="forwardShare" size={19}/>{busy?'Manage sharing':!canServe?'End party first':
            'Share '+(item.stream?'stream':item.audioOnly?'audio':series.length?'series':'movie')}</button>
          {party&&<button aria-label="Watch Party" disabled={busy} onClick={()=>{
            setMoviePartySource(!phone&&movieCastDetails?item.id:undefined)
            dialog('Watch Party')
          }}><Icon name="people" size={19}/>Watch Party</button>}
        </div>
      </div>
    }
    if(name==='Share')return <div className={'server share-menu'+(device?.platform==='windows'&&!details&&tab==='Home'?' home-share-menu':' ')}>
      {server&&<button className="server-entry" aria-label="Local Share" disabled={!canServe} data-primary={!returningFromFinder.current||undefined} onClick={()=>{reviewTitle(undefined);dialog('Local Server')}}>
        <Icon name="localServer"/><span><strong>Local Share</strong><small>{!canServe?'End Watch Party first':busy?'Manage this connection':'Watch independently'}</small></span><Icon name="right" size={18}/>
      </button>}
      {server&&<button className="server-entry" aria-label="Find a server" disabled={!canServe||busy} data-primary={returningFromFinder.current||undefined} onClick={()=>{reviewTitle(undefined);dialog('Find a server')}}>
        <Icon name="findServer"/><span><strong>Find a server</strong><small>Connect on Wi-Fi or hotspot</small></span><Icon name="right" size={18}/>
      </button>}
      {party&&<button className="server-entry" aria-label="Watch Party" disabled={busy} onClick={()=>dialog('Watch Party')}>
        <Icon name="people"/><span><strong>Watch Party</strong><small>{busy?'Disconnect sharing first':party.role==='off'?'Watch together in sync':'Return to your group'}</small></span><Icon name="right" size={18}/>
      </button>}
    </div>
    if(name==='Cast'&&server){
      if(server.role==='guest'&&castMedia(server))return <LocalServer castSession close={close}/>
      if(details&&item?.stream&&!busy)return <StreamSharing item={item} start={()=>startForSharing(item,'Cast')}/>
      if(details&&item&&!item.stream)return <CastControls server={server} item={item} fromDetails
        movieDetails={movieCastDetails} close={close}/>
      return <CastMenu server={server} receive={()=>dialog('Receive Cast')} close={close} stream={v=>startForSharing(v,'Cast')}/>
    }
    if(name==='Playlists')return <Playlists item={details?item:undefined} close={close}/>
    if(name==='Open-source licences')return <Licences/>
    if(name==='Find a server')return <LocalServer key="discovery" discover close={close} back={()=>{returningFromFinder.current=tab==='Home'&&!details;send('serverClear');dialog('Share')}}/>
    if(name==='Local Server'||name==='Receive Cast')return <LocalServer initialTitle={name==='Local Server'?shareTarget:undefined} receive={name==='Receive Cast'} close={close}/>
    if(name==='Settings')return <>{!setting&&details&&item?.episode==null&&(device?.tv||device?.platform==='windows')&&
      <Choice name="Title options" action={()=>dialog('More options')}/>}<Settings privacy={<StreamPrivacy changing={changingProxy} toggle={enabled=>{
      changeProxy(true)
      send('streamProxyOnly',{enabled})
    }}/>} section={settingGroup} expand={openGroup} licences={()=>dialog('Open-source licences')} confirmClear={()=>dialog('Clear library')} select={setting} pick={options} filter={settingFilter} search={filterSettings}/></>
    if(name==='Watch Party')return movieShareChild&&item?
      <MovieShareParty item={item} stream={v=>startForSharing(v,'Watch Party')}/>:
      <Party item={item} stream={v=>startForSharing(v,'Watch Party')}/>
    if(name==='Browse')return <>
      {(['Shows','Movies','Recently Added'] as Tab[]).map(t=>
        <Choice key={t} name={t} action={()=>go(t)}/>)}
      {!!category('Audio').length&&<Choice name="Audio" action={()=>go('Audio')}/>}
      <Choice name="Add to library" action={add}/>
      <RefreshLibrary close={()=>dialog(undefined)}/>
      {streamLink}
      {lists}
      {canCast&&<Choice name={castMedia(server)?'Casting':'Cast'} action={castAction}/>}
      {!phone&&<Choice name="Settings" action={settings}/>}
    </>
    if(name==='Add to library')return source()
    if(!item)return null
    const matchable=!!(details&&device?.metadataMatch&&!item.audioOnly&&item.id>0&&item.id!==2147483647&&
      !busy&&(!party||party.role==='off'&&!party.connecting))
    if(name==='Fix title match')return matchable?<MatchTitle key={item.id} item={item} close={()=>dialog(undefined)}/>:null
    return <>
      <Choice name="Play from beginning" action={()=>play(item,'restart')}/>
      {!item.finished&&item.position>0&&item.duration>0&&<Choice name={item.hidden?'Restore to Continue Watching':'Remove from Continue Watching'}
        action={()=>{send('watching',{id:item.id,hidden:!item.hidden});dialog(undefined)}}/>}
      {lists}
      {matchable&&<Choice name="Fix title match" action={()=>dialog('Fix title match')}/>}
      {device?.scene&&details?.entries.some(i=>library.scenes?.[items[i].id]!=null)&&
        <Choice name="Restore automatic series artwork" action={()=>{send('scene',{id:item.id,position:null});dialog(undefined)}}/>}
      <Choice name="Remove from library" action={()=>dialog('Remove from library')}/>
    </>
  }

  return <>{showPage&&<div inert={!!active} aria-hidden={active?true:undefined}
      onFocusCapture={e=>{if(!active)lastFocus.current=e.target as HTMLElement}}
      className={'app '+(phone?'phone ':'')+(classic?'classic ':'')+(validAt?'browsing ':'')+(details?'show-detail ':'')+
        (tab==='Home'?'landing':'category')} ref={view}
      onWheel={scrollDeck} onContextMenu={e=>{if(!(e.target instanceof HTMLInputElement))e.preventDefault()}}>
    {details&&<Detail key={selection} row={details} open={openPoster} back={()=>pick(null)} go={go} settings={settings} more={()=>dialog('More options')} cast={castTitle||(keepCast?castAction:undefined)} castUnavailable={keepCast&&!castTitle?castUnavailable:undefined} share={server||party?showSharing:undefined}
      shareAt={!small?'rail':phone?'actions':'header'}
      blocked={!allowPreview||!!modal} languages={kind=>{
        enablePreview(previewed.current);setKind(kind);dialog('Audio & Subtitles')
      }}/>}
    {/* Preserve the source grid, decoded artwork and focus targets beneath
        details. Hidden browsing never schedules previews or title lookups. */}
    <div className="browse-page" hidden={!!details||mobileSettings} inert={!!details||mobileSettings}>
      <nav className="navbar">
        <div className="leading"><button className="tool home-mark" aria-label="Go to Home" title="Home" onClick={()=>go('Home')}><AppMark/></button></div>
        <div ref={navTabs} className="top-tabs" data-stream={streamPage||undefined}>
          {!phone&&<button className="tab-search" aria-label="Search" title="Search" onClick={()=>go('Search')} aria-current={tab==='Search'?'page':undefined}><Icon name="search"/></button>}
          {browseTabs.map(t=>(!phone||t!=='Home')&&<button key={t} onClick={()=>go(t)} aria-current={tab===t?'page':undefined}>{t}</button>)}
          {!phone&&device.torrent&&<button className="stream-destination" aria-current={streamPage?'page':undefined} onClick={stream}>Stream</button>}
        </div>
        {phoneSection?<div className="mobile-section">
          <Tool name="back" label={streamPage?'Close Stream':'Back to Home'} click={()=>go('Home')}/><h1>{tabTitle}</h1>
        </div>:classic?<button className="mobile-title" onClick={()=>go('Home')}><AppMark/>{tab}</button>:
          <div className="mobile-title full-title tight">{rows.length?'Open Player':tabTitle}</div>}
        <div className="trailing">
          {!phone&&classic&&tab==='Home'&&<Tool name="search" label="Search" click={()=>go('Search')}/>}
          {(server||party)&&<Tool name="forwardShare" label="Share" click={showSharing}/>}
          <Tool pending={libraryPending&&!!rows.length} name="add" label={classic?'Add local video':'Add video'} click={add}/>
          {(canCast||keepCast)&&<Tool name="cast" label="Cast" click={castAction} unavailable={canCast?undefined:castUnavailable}/>}
          {!phone&&<Tool name="settings" label="Settings" click={settings}/>}
          <Tool name="menu" label="Browse" click={()=>dialog('Browse')}/></div>
      </nav>
      {validAt?<Deck shelves={shelves} at={validAt} move={browse} open={open}/>:<div ref={scroller} className={streamPage?'feed stream-feed':tab==='Home'&&!rows.length?'feed empty-home':'feed'}
        onScroll={e=>{const el=e.currentTarget
          view.current?.classList.toggle('scrolled',el.scrollTop>35)
          if(tab!=='Home'&&el.scrollHeight-el.scrollTop-el.clientHeight<380&&limit<filtered.length)setLimit(limit+pageSize)
        }}>
        {tab==='Home'?<>
          {classic&&!!rows.length&&<div className="filters home-filters">
            {(['Shows','Movies','Recently Added'] as Tab[]).map(t=><button key={t} onClick={()=>go(t)}>{t}</button>)}
            <button onClick={()=>dialog('Browse')}>Categories <Icon name="down" size={13}/></button>
          </div>}
          {!!rows.length&&browsing&&<Hero key={items[browsing.current].id} classic={classic} row={browsing} open={open}
            choose={feature.canChoose?featureBy:undefined} preparing={!!feature.nextId}
            blocked={!!details||!!active||!!modal||!!hover&&hover!==item?.id}/>}
          {!rows.length?<EmptyLibrary device={device} pending={libraryPending} stream={stream} search={()=>go('Search')}/>:<>
            {[...homeRows.slice(0,1),{title:'Continue Watching',rows:watching},{title:'Stream',rows:category('Stream')},...homeRows.slice(1)].map((g,i)=>
              <Rail key={g.title} name={g.title} first={i===0&&g.title!=='Continue Watching'}
                focus={focusPoster} rows={g.rows} open={openPoster}
                all={g.title==='Continue Watching'?undefined:g.title==='Stream'?()=>go('Stream'):()=>go(('Genre:'+g.title) as Tab)}/>)}
            <Rail name="Audio" focus={focusPoster} rows={category('Audio')} open={openPoster} all={()=>go('Audio')}/>
          </>}
        </>:streamPage?<main className="stream-page" aria-label="Stream">
          {!phoneSection&&<header><h1>Stream</h1><Tool name="close" label="Close Stream" click={close}/></header>}
          <TorrentPicker covered={!!modal} changing={changingProxy} settings={()=>{settings();filterSettings('proxy')}} busy={busy||!!(party&&(party.role!=='off'||party.connecting))}/>
        </main>:<section className="collection" key={tab}>
          {(!phoneSection||tab==='Search')&&<div className="collection-title">
            {tab==='Search'?<input type="search" autoComplete="off" placeholder="Search movies and shows" aria-label="Search" aria-busy={query!==resultsQuery} className="query"
              maxLength={140} enterKeyHint="search" value={query} onChange={e=>{
                search(e.currentTarget.value);setLimit(pageSize);focus(0)
                last.current=0;savedScroll.current=0
                if(scroller.current)scroller.current.scrollTop=0
              }}/>:<h1>{tabTitle}</h1>}
            {tab==='Search'&&(query!==resultsQuery?<LoadingRing className="query-pending" label="Searching library"/>:
              <span aria-hidden="true" className="search-symbol"><Icon name="search" size={20}/></span>)}
            {!phone&&<Tool label="Add to library" name="add" click={add}/>}
          </div>}
          {small&&tab!=='Search'&&<div className="filters">
            {(['Shows','Movies','Recently Added'] as Tab[]).map(t=>
              <button aria-pressed={t===tab} key={t} onClick={()=>go(t===tab?'Home':t)}>{t}</button>)}
          </div>}
          {categories.length>0&&<div className="genre-filter" role="group" aria-label={tabTitle+' genres'}>
            {categories.length===1?<span>{categories[0].title}</span>:<>
              <button aria-pressed={!selectedGenre} onClick={()=>chooseGenre('')}>All</button>
              {categories.map(g=><button key={g.title} aria-pressed={selectedGenre===g}
                onClick={()=>chooseGenre(g.title)}>{g.title}</button>)}
            </>}
          </div>}
          {!!filtered.length?<div className="grid" onMouseLeave={()=>focus(0)}>
            {filtered.slice(0,limit).map((row,i)=><Poster key={items[row.entries[0]].id} eager={i<6} row={row} timeline={tab==='Movies'} open={openPoster} focus={focusPoster}/>)}
          </div>:<div className="empty">
            {libraryPending?<LoadingRing/>:<Icon name="library" size={48}/>}
            <p>{libraryPending?'Updating library…':tab==='Search'?'No matching titles':'No video'}</p>
            <button className="cta light" onClick={add}>Add to library</button>
          </div>}
        </section>}
      </div>}
    </div>
    {mobileSettings&&<section key={setting?.key||'settings'} className="panel phone-settings" aria-label={setting?.label||'Settings'}>
      <header className="panel-header">
        <Tool name="back" label={setting?'Back to Settings':'Back'} click={close}/>
        <h2>{setting?.label||'Settings'}</h2>
      </header>
      <div className="panel-content">{sheet('Settings')}</div>
    </section>}
    {!details&&<nav className="bottom-bar" aria-label="Main navigation" data-stream={device.torrent||undefined}>
        {classic||phone?<>{destinations.map((t,i)=>
          <button key={t} onClick={()=>go(t)} aria-label={t} aria-current={!mobileSettings&&tab===t?'page':undefined} className={'mobile-dest '+(!mobileSettings&&tab===t?'active':'')}>
            <Icon name={['home','search'][i]}/>{t}
          </button>)}
          {device.torrent&&<button aria-label="Stream" className={'mobile-dest stream-destination'+(streamPage&&!mobileSettings?' active':'')} aria-current={streamPage&&!mobileSettings?'page':undefined} onClick={stream}><Icon name="stream"/>Stream</button>}
          <button className={'mobile-dest'+(mobileSettings?' active':'')} aria-label="Settings" aria-current={mobileSettings?'page':undefined} onClick={settings}><Icon name="settings"/>Settings</button>
        </>:<>
          {(['Search','Home'] as Tab[]).map((t,i)=>
            <Tool name={['search','home'][i]} key={t} label={t} style={tab===t?'active':''} click={()=>go(t)}/>)}
          {device.torrent&&<Tool name="stream" label="Stream" style={streamPage?'active':''} click={stream}/>}
          <Tool name="settings" label="Settings" click={settings}/>
        </>}
      </nav>}
    {choosing&&item?<LanguageDialog key={item.id} id={item.id} streams={streams?.id===item.id?streams:null} only={trackKind} close={close}/>:
      modal==='Clear library' ? <RemovePrompt close={close} remove={()=>{
        go('Home');send('clearLibrary')
      }}/> : modal==='Remove from library' ? item&&<RemovePrompt item={item} close={close} remove={()=>{
        pick(null);dialog(undefined);send('forget',{id:item.id})
      }}/> : modal&&!choosing&&!mobileSettings&&<PanelView key={setting?.key||modal} title={setting?.label||modal} close={close}
        movieShareChild={movieShareChild||modal==='Local Server'&&!!shareTarget&&movieCastDetails&&!phone} movieCastOrigin={modal==='Cast'&&movieCastDetails&&server?.role==='off'&&!server.connecting}>{sheet(modal)}</PanelView>}
  </div>}
    {active&&<Player key={video?.mediaId?'shared-'+video.mediaId:active.id} item={active}
      initialMenu={afterStream?.id===active.id?afterStream.menu:undefined}/>}
    <CastFeedback server={server}/>
    <Notice/>
  </>
}
const root=createRoot(document.getElementById('root')!)
root.render(<App/>)
