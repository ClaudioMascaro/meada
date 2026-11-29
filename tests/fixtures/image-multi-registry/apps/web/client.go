package client

import (
	"net/http"
	"os"
)

func Orders() (*http.Response, error) {
	return http.Get(os.Getenv("SHOP_URL") + "/orders/1")
}
