package cms

type Article struct {
	Item
	Tags []string
}
type Photo struct{ Item }
type Video struct{ Item }

func (a *Article) Tag(t string)  { a.Tags = append(a.Tags, t) }
func (p *Photo) Caption() string { return p.Title }
func (v *Video) Name() string    { return v.Title }
