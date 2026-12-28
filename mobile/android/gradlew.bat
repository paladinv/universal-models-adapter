@echo off
setlocal
set "APP_HOME=%~dp0"
if not defined GRADLE_USER_HOME set "GRADLE_USER_HOME=%APP_HOME%..\..\.build\gradle"
set "TEMP=%APP_HOME%..\..\.build\tmp"
set "TMP=%TEMP%"
if not exist "%GRADLE_USER_HOME%" mkdir "%GRADLE_USER_HOME%"
if not exist "%TMP%" mkdir "%TMP%"
if defined JAVA_HOME (set "JAVA_EXE=%JAVA_HOME%\bin\java.exe") else (set "JAVA_EXE=java.exe")
"%JAVA_EXE%" -Djava.io.tmpdir="%TMP%" -classpath "%APP_HOME%gradle\wrapper\gradle-wrapper.jar" org.gradle.wrapper.GradleWrapperMain -p "%APP_HOME%" %*
