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
