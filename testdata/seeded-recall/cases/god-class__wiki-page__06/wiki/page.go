package wiki

type Page struct {
	Title, body string
	history     []string
	views       int
	owner       string
	editors     map[string]bool
	locked      bool
	tags        []string
}

func (p *Page) Edit(by, text string) bool {
	if p.locked || !p.CanEdit(by) {
		return false
	}
	p.history = append(p.history, p.body)
	p.body = text
	return true
}
func (p *Page) Body() string { p.views++; return p.body }
func (p *Page) Undo() {
	if n := len(p.history); n > 0 {
		p.body = p.history[n-1]
		p.history = p.history[:n-1]
	}
}
func (p *Page) Revisions() int        { return len(p.history) }
func (p *Page) Grant(u string)        { p.editors[u] = true }
func (p *Page) Revoke(u string)       { delete(p.editors, u) }
func (p *Page) CanEdit(u string) bool { return u == p.owner || p.editors[u] }
func (p *Page) Lock()                 { p.locked = true }
func (p *Page) Tag(t string)          { p.tags = append(p.tags, t) }
func (p *Page) Tags() []string        { return p.tags }
func (p *Page) Views() int            { return p.views }
