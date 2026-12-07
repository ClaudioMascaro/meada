// Package twowrap: two helpers in a row and a variadic argument.
package twowrap

import (
	"fmt"
	"net/http"

	"example.com/client/config"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient(cfg *config.Flat) *Client {
	return &Client{
		BaseURL:    cfg.Two.Host,
		HTTPClient: &http.Client{},
	}
}

func (c *Client) doRequest(method, path string, expectedStatus ...int) (int, error) {
	return c.doRequestWithClient(c.HTTPClient, method, path, expectedStatus...)
}

func (c *Client) doRequestWithClient(httpClient *http.Client, method, path string, expectedStatus ...int) (int, error) {
	url := fmt.Sprintf("%s%s", c.BaseURL, path)
	req, err := http.NewRequest(method, url, nil)
	if err != nil {
		return 0, err
	}
	_, err = httpClient.Do(req)
	return 0, err
}

func (c *Client) ListOrders() error {
	_, err := c.doRequest("GET", "/two/orders", 200)
	return err
}
