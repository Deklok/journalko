// A phone's layout: the web build turns it on below 640 px, together with the class `phone` on <html>
// that the styles read. The app never does.
export const phone = $state({ current: false });
