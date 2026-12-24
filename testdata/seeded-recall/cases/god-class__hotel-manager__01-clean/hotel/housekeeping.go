package hotel

type Housekeeping struct {
	cleaned, dirty, maintenance map[int]bool
}

func (k *Housekeeping) MarkDirty(r int) { k.dirty[r] = true; k.cleaned[r] = false }
func (k *Housekeeping) MarkClean(r int) { k.cleaned[r] = true; k.dirty[r] = false }
func (k *Housekeeping) Maintain(r int)  { k.maintenance[r] = true }
func (k *Housekeeping) Fixed(r int)     { k.maintenance[r] = false }
func (k *Housekeeping) DirtyCount() int { return len(k.dirty) }
