package gui

type Image struct {
	Widget
	Src string
}

func (i *Image) Draw() string { return i.Src }
