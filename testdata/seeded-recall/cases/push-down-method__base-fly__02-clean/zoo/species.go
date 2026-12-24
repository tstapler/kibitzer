package zoo

type Bird struct{ Animal }
type Dog struct{ Animal }
type Fish struct{ Animal }

func (b *Bird) Fly(h int) int {
	if h > 100 {
		return 100
	}
	return h
}

func Soar(b *Bird) int            { return b.Fly(500) }
func Feed(d *Dog, f *Fish) string { return d.Eat() + f.Eat() }
