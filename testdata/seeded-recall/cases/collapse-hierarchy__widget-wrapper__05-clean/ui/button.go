package ui

type Button struct {
	Label string
	Click func()
}

func (b *Button) Press() {
	if b.Click != nil {
		b.Click()
	}
}

func NewButton(label string, f func()) *Button { return &Button{Label: label, Click: f} }
