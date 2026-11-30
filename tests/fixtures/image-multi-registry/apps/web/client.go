package client

import (
	"net/http"
	"os"
)

func Orders(id string) (*http.Response, error) {
	return http.Get(os.Getenv("SHOP_URL") + "/orders/" + id)
}
