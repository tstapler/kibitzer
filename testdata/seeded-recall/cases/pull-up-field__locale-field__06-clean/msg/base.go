package msg

type Base struct {
	To     string
	Locale string
}

func (b *Base) Lang() string { return b.Locale }
