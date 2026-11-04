const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('launcher', {
  minimize: () => ipcRenderer.send('window:minimize'),
  toggleMaximize: () => ipcRenderer.send('window:toggle-maximize'),
  close: () => ipcRenderer.send('window:close'),
  onMaximizedChange: (cb) => ipcRenderer.on('window:maximized', (_e, value) => cb(value)),
  chooseFolder: (defaultPath) => ipcRenderer.invoke('dialog:choose-folder', defaultPath),
  defaultInstallPath: () => ipcRenderer.invoke('app:default-install-path'),
});
