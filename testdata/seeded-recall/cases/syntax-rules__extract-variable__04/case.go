package ranking

type Doc struct {
	Clicks, Views, AgeDays int
	Rating                 float64
}

// Score ranks a document for search results.
func Score(d Doc) float64 {
	return (float64(d.Clicks)/float64(d.Views+1))*0.5 + d.Rating/5*0.3 + (1/(1+float64(d.AgeDays)/30))*0.2 - func() float64 {
		if d.Views < 10 {
			return 0.1
		}
		return 0
	}()
}
