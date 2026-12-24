package docs

type Document struct {
	Title string
	Lines []string
}

func (d *Document) Len() int { return len(d.Lines) }

func (d *Document) ToCSV() string {
	out := ""
	for _, l := range d.Lines {
		out += l + ","
	}
	return out
}
