package gui

type Image struct {
	Widget
	Src string
}

func (i *Image) Show()        { i.Visible = true }
func (i *Image) Draw() string { return i.Src }
