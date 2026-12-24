package zoo

type Bird struct{ Animal }
type Dog struct{ Animal }
type Fish struct{ Animal }

func Soar(b *Bird) int            { return b.Fly(500) }
func Feed(d *Dog, f *Fish) string { return d.Eat() + f.Eat() }
