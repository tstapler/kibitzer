package gui

type Label struct {
	Widget
	Text string
}

func (l *Label) Draw() string { return l.Text }
