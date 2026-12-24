package ui2

type Button struct {
	Widget
	Label string
}

func NewButton(id, label string) *Button { return &Button{Widget: newWidget(id), Label: label} }
