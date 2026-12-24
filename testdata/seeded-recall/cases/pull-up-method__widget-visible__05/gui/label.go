package gui

type Label struct {
	Widget
	Text string
}

func (l *Label) Show()        { l.Visible = true }
func (l *Label) Draw() string { return l.Text }
