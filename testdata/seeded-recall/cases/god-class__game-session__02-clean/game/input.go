package game

type Input struct {
	keys, buttons  map[string]bool
	mouseX, mouseY int
}

func (i *Input) KeyDown(k string)   { i.keys[k] = true }
func (i *Input) KeyUp(k string)     { i.keys[k] = false }
func (i *Input) Click(b string)     { i.buttons[b] = true }
func (i *Input) MoveMouse(x, y int) { i.mouseX, i.mouseY = x, y }
