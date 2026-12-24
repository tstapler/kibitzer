package wiki

type Page struct {
	Title string
	body  string
	views int
	tags  []string
	hist  History
	ACL   ACL
}

func (p *Page) Edit(by, text string) bool {
	if !p.ACL.CanEdit(by) {
		return false
	}
	p.hist.Push(p.body)
	p.body = text
	return true
}
func (p *Page) Body() string   { p.views++; return p.body }
func (p *Page) Tag(t string)   { p.tags = append(p.tags, t) }
func (p *Page) Tags() []string { return p.tags }
func (p *Page) Views() int     { return p.views }
