package docs

type Document struct {
	Title string
	Lines []string
}

func (d *Document) Len() int { return len(d.Lines) }
