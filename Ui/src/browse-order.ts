import type {Library,Row,Video} from './native'

// The native rows are ordered by last play and contain indices into a new
// items array after every refresh. Keep only identities between snapshots.
// Shows are grouped by lowercased title in the catalog. A film always has
// a numeric identity, including films with the same name as a show.
export type BrowseKey=string|number
function browseKey(items:Video[],row:Row):BrowseKey {
  const current=items[row.current]
  return current.episode==null?current.id:(current.stream?'stream:':'')+current.title.toLowerCase()
}

export function browseOrder({items,rows}:Library,previous:BrowseKey[]){
  const nativeKeys=rows.map(row=>browseKey(items,row))
  const fresh=new Map(nativeKeys.map((key,i)=>[key,rows[i]]))
  const ordered:Row[]=[]
  const keys:BrowseKey[]=[]
  for(const key of previous){
    const row=fresh.get(key)
    if(!row)continue
    keys.push(key)
    ordered.push(row)
    fresh.delete(key)
  }
  // New imports still appear first in Recently Added. Append them to the
  // current browsing order without displacing a visible or focused poster.
  for(const [key,row] of fresh){
    keys.push(key)
    ordered.push(row)
  }
  return {ordered,keys,nativeKeys}
}

export type DeckPosition={shelf:string;key:BrowseKey;column:number}
export function deckColumn(rows:number[],keys:BrowseKey[],position?:DeckPosition){
  if(!position)return 0
  const current=rows.findIndex(i=>keys[i]===position.key)
  return current>=0?current:Math.min(position.column,rows.length-1)
}
