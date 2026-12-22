import { useCallback, useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import { apiFetch } from '../../api'
import { useBasket, type BasketComponent } from '../../context/BasketContext'

type CatalogComponent = BasketComponent & {
  description: string
  location: string
  categoryId: string
  lowStockThreshold: number
  borrowed: number
  owned: number
  hasImage: boolean
}
type Category = { id: string; name: string }
type Catalog = { components: CatalogComponent[]; categories: Category[] }

function ComponentPlaceholder({ name }: { name: string }) {
  return <div aria-hidden="true" className="component-placeholder"><svg viewBox="0 0 120 82" role="presentation"><path d="M20 64h80M30 52l14-15 14 11 13-23 19 27" /><circle cx="86" cy="24" r="5" /><path d="M25 18h19M18 27h9" /></svg><span>{name.slice(0, 1).toUpperCase()}</span></div>
}

export default function Browse() {
  const [catalog, setCatalog] = useState<Catalog>({ components: [], categories: [] })
  const [query, setQuery] = useState('')
  const [category, setCategory] = useState('')
  const [storage, setStorage] = useState('')
  const [mode, setMode] = useState('')
  const [quantities, setQuantities] = useState<Record<string, number>>({})
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(true)
  const { add, lines } = useBasket()

  const load = useCallback(async () => {
    setLoading(true)
    const params = new URLSearchParams()
    if (query.trim()) params.set('q', query.trim())
    if (category) params.set('category', category)
    if (storage) params.set('storage', storage)
    if (mode) params.set('mode', mode)
    try {
      const result = await apiFetch<Catalog>(`/components${params.size ? `?${params.toString()}` : ''}`)
      setCatalog(result)
      setError('')
    } catch {
      setError('The inventory catalog could not be loaded. Sign in with an active member account and try again.')
    } finally {
      setLoading(false)
    }
  }, [category, mode, query, storage])

  useEffect(() => { void load() }, [load])

  function addToBasket(component: CatalogComponent) {
    const quantity = quantities[component.id] ?? (component.consumptionThreshold ?? 1)
    if (component.trackingMode === 'CONSUMABLE' && quantity < (component.consumptionThreshold ?? 1)) return
    add(component, quantity)
    setMessage(`${quantity} ${component.unit} of ${component.name} added to your basket.`)
  }

  return (
    <main className="member-page">
      <header className="member-page-head"><div><div className="admin-eyebrow">LAB COMPONENTS</div><h1>Browse inventory</h1><p>Find parts and add them to the right request group.</p></div><Link className="admin-button primary" to="/review">Review basket · {lines.length}</Link></header>
      {message && <p className="admin-message" role="status">{message}</p>}
      {error && <p className="admin-message error" role="alert">{error}</p>}
      <section aria-label="Catalog filters" className="member-filter-bar">
        <label>Search<input aria-label="Search inventory" onChange={(event) => setQuery(event.target.value)} placeholder="Name, description, location" value={query} /></label>
        <label>Category<select aria-label="Filter category" onChange={(event) => setCategory(event.target.value)} value={category}><option value="">All categories</option>{catalog.categories.map((item) => <option key={item.id} value={item.id}>{item.name}</option>)}</select></label>
        <label>Storage<select aria-label="Filter storage" onChange={(event) => setStorage(event.target.value)} value={storage}><option value="">All storage</option><option value="OPEN">Open shelf</option><option value="LOCKED">Locked cabinet</option></select></label>
        <label>Type<select aria-label="Filter component type" onChange={(event) => setMode(event.target.value)} value={mode}><option value="">All types</option><option value="RETURNABLE">Returnable</option><option value="CONSUMABLE">Consumable</option></select></label>
      </section>
      {loading ? <p className="member-empty-state">Loading components…</p> : catalog.components.length === 0 ? <p className="member-empty-state">No components match these filters.</p> : <section aria-label="Inventory components" className="component-grid">
        {catalog.components.map((component) => {
          const quantity = quantities[component.id] ?? (component.consumptionThreshold ?? 1)
          const inBasket = lines.find((line) => line.id === component.id)
          const threshold = component.consumptionThreshold ?? 1
          const actionDisabled = component.trackingMode === 'CONSUMABLE'
            ? quantity < threshold || quantity > component.available
            : component.storageType === 'OPEN' && (component.available < 1 || quantity > component.available)
          return <article className="component-card" key={component.id}>
            <div className="component-image-wrap">{component.hasImage && <img alt={`${component.name} component`} onError={(event) => { event.currentTarget.hidden = true }} src={`/api/components/${component.id}/image`} />}<ComponentPlaceholder name={component.name} /></div>
            <div className="component-card-body"><div className="component-card-topline"><span className="component-category">{component.categoryName}</span><span className={component.storageType === 'LOCKED' ? 'admin-pill warning' : 'admin-pill'}>{component.storageType === 'LOCKED' ? 'LOCKED' : 'OPEN SHELF'}</span></div><h2>{component.name}</h2><p className="component-description">{component.description || 'No component description provided.'}</p><p className="component-availability"><strong>{component.available}</strong> available · {component.unit}</p><p className="component-location">{component.location || 'Location not set'}</p>{component.trackingMode === 'CONSUMABLE' && <span className="component-threshold">Consumable · minimum take {threshold} {component.unit}</span>}
              <div className="component-add-row"><label>Quantity<input aria-label={`Quantity for ${component.name}`} min="1" onChange={(event) => setQuantities({ ...quantities, [component.id]: Number(event.target.value) })} type="number" value={quantity} /></label><button className="admin-button primary" disabled={actionDisabled} onClick={() => addToBasket(component)} type="button">{inBasket ? 'Update basket' : component.storageType === 'LOCKED' ? 'Request' : 'Add'}</button></div>
              {component.trackingMode === 'CONSUMABLE' && quantity < threshold && <span className="component-validation-note">Quantity must meet the minimum take.</span>}
            </div>
          </article>
        })}
      </section>}
    </main>
  )
}
