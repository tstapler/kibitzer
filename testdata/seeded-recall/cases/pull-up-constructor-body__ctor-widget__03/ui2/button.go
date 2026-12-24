package ui2

type Button struct {
	Widget
	Label string
}

func NewButton(id, label string) *Button {
	b := &Button{Label: label}
	b.ID = id
	b.Visible = true
	b.Enabled = true
	return b
}
